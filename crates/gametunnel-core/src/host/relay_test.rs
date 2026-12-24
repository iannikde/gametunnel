//! Ein Selbsttest benutzt zwei kurzlebige iroh-Identitäten am aktiven Relay.
//! Die normale Anmeldung, Freunde, Portfreigaben und der Host bleiben unberührt.
use std::net::Ipv4Addr;
use std::time::Duration;

use iroh::endpoint::{Connection, PortmapperConfig, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey, Watcher};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use super::{HostService, lock};
use crate::endpoint::{ALPN, transport_config};
use crate::forward::host::{HostForwarder, PortGrants};
use crate::paths::{PathKind, current_path};
use crate::web::{WebAccess, WebError, WebGrant, WebTarget};

#[derive(Default)]
pub(super) struct SelfInvite {
    // Nur ein Platzhalter in der lokalen Spielerliste, nie eine Freundes-ID.
    id: Option<EndpointId>,
    enabled: bool,
    active: Option<CancellationToken>,
}

impl SelfInvite {
    pub(super) fn matches(&self, id: &EndpointId) -> bool {
        self.enabled && self.id == Some(*id)
    }

    pub(super) fn blocks(&self, id: &EndpointId) -> bool {
        !self.matches(id)
            && self
                .active
                .as_ref()
                .is_some_and(|stop| !stop.is_cancelled())
    }

    fn stop(&mut self) {
        if let Some(stop) = self.active.take() {
            stop.cancel();
        }
    }
}

impl HostService {
    /// Erst die bestätigte Einladung baut eine Verbindung auf.
    pub fn set_self_invite_enabled(&self, enabled: bool) -> Option<EndpointId> {
        let test = &mut lock(&self.inner.access).self_invite;
        test.enabled = enabled;
        if !enabled {
            test.stop();
            return None;
        }
        Some(
            *test
                .id
                .get_or_insert_with(|| SecretKey::generate().public()),
        )
    }

    fn reserve_self_test(&self, guest: &EndpointId, game_id: &str) -> Result<WebGrant, WebError> {
        let mut access = lock(&self.inner.access);
        if !access.self_invite.matches(guest) {
            return Err(WebError::SelfInviteDisabled);
        }
        let game = access
            .web_games
            .iter()
            .find(|g| g.info.id == game_id)
            .ok_or(WebError::UnknownGame)?;
        let WebTarget::Couch(room) = &game.target else {
            return Err(WebError::UnknownGame);
        };
        access.check_guest(game, guest)?;
        // Dieselbe Zuordnung wie bei echten Gästen, einschließlich Split-Screen.
        let grant = game.grant(guest, &room.cancellation())?;
        access.self_invite.stop();
        access.self_invite.active = Some(grant.cancel.clone());
        Ok(grant)
    }

    pub async fn open_self_test(
        &self,
        guest: &EndpointId,
        game_id: &str,
    ) -> Result<WebAccess, WebError> {
        let mut grant = self.reserve_self_test(guest, game_id)?;
        let stop = grant.cancel.clone();
        let pending = stop.clone().drop_guard();
        let link = tokio::select! {
            biased;
            _ = stop.cancelled() => return Err(WebError::Expired),
            result = tokio::time::timeout(Duration::from_secs(15), connect_relay(&self.inner.endpoint)) => {
                result.map_err(|_| WebError::RelayUnavailable)??
            }
        };
        // Nur dieser lokale, kurzlebige Gast darf eine Empfehlung übernehmen.
        // Ein URL-Fragment oder eine Nachricht eines Freundes reicht dafür nie.
        let WebTarget::Couch(room) = &mut grant.target else {
            return Err(WebError::UnknownGame);
        };
        let host = std::sync::Arc::downgrade(&self.inner);
        let id = game_id.to_owned();
        let cancel = stop.clone();
        room.attach_viewer(crate::couch::ViewerContext::relay_test(
            link.host_conn.clone(),
            move |settings| {
                host.upgrade().is_some_and(|inner| {
                    HostService { inner }
                        .apply_stream_settings(&id, settings, Some(&cancel))
                        .is_ok()
                })
            },
        ));
        let access = WebAccess::relay_test(link.guest_conn, &grant);
        let forwarder = HostForwarder::new(Ipv4Addr::LOCALHOST.into(), PortGrants::default())
            .with_web(watch::channel(vec![grant]).1);
        self.inner.runtime.spawn(async move {
            let _guard = pending;
            forwarder.serve_until(link.host_conn, stop.clone()).await;
            stop.cancel();
            tokio::join!(link.host.close(), link.guest.close());
        });
        Ok(access)
    }
}

struct Link {
    host: Endpoint,
    guest: Endpoint,
    host_conn: Connection,
    guest_conn: Connection,
}

async fn connect_relay(endpoint: &Endpoint) -> Result<Link, WebError> {
    let relay = endpoint
        .home_relay_status()
        .get()
        .into_iter()
        .find(|relay| relay.is_connected())
        .map(|relay| relay.url().clone())
        .ok_or(WebError::RelayUnavailable)?;
    let resolver = endpoint
        .dns_resolver()
        .map_err(|_| WebError::RelayUnavailable)?;
    let builder = || {
        let builder = Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .portmapper_config(PortmapperConfig::Disabled)
            .dns_resolver(resolver.clone())
            .relay_mode(RelayMode::custom([relay.clone()]))
            .transport_config(transport_config());
        // Das lokale Testrelay verwendet ein flüchtiges, selbstsigniertes Zertifikat.
        #[cfg(test)]
        let builder = if relay.host_str() == Some("127.0.0.1") {
            builder.ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify())
        } else {
            builder
        };
        builder
    };
    let (host, guest) = tokio::try_join!(
        builder().alpns(vec![ALPN.to_vec()]).bind(),
        builder().bind()
    )
    .map_err(|_| WebError::RelayUnavailable)?;
    tokio::join!(host.online(), guest.online());
    let addr = EndpointAddr::new(host.id()).with_relay_url(relay);
    let accept = async {
        host.accept()
            .await
            .ok_or(WebError::RelayUnavailable)?
            .await
            .map_err(|_| WebError::RelayUnavailable)
    };
    let connect = async {
        guest
            .connect(addr, ALPN)
            .await
            .map_err(|_| WebError::RelayUnavailable)
    };
    let (host_conn, guest_conn) = tokio::try_join!(accept, connect)?;
    if host_conn.remote_id() != guest.id()
        || guest_conn.remote_id() != host.id()
        || !current_path(&guest_conn).is_some_and(|p| p.kind == PathKind::Relay)
    {
        return Err(WebError::RelayUnavailable);
    }
    Ok(Link {
        host,
        guest,
        host_conn,
        guest_conn,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::ConfigDir,
        couch::{CouchMode, Session},
    };
    use futures_util::{SinkExt, StreamExt};
    use tokio::time::timeout;
    use tokio_tungstenite::{
        client_async,
        tungstenite::{Message, client::IntoClientRequest},
    };

    #[tokio::test]
    async fn relay_unavailable_never_falls_back_to_local_access() {
        let dir = tempfile::tempdir().unwrap();
        let ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let host = HostService::start(ep, ConfigDir::new(dir.path())).unwrap();
        host.add_couch(Session::new(CouchMode::Window)).unwrap();
        let game = host.snapshot().web_games.remove(0);
        let stranger = SecretKey::generate().public();
        assert!(matches!(
            host.open_self_test(&stranger, &game.id).await,
            Err(WebError::SelfInviteDisabled)
        ));
        let guest = host.set_self_invite_enabled(true).unwrap();
        assert!(matches!(
            host.open_self_test(&stranger, &game.id).await,
            Err(WebError::SelfInviteDisabled)
        ));
        assert!(matches!(
            host.open_self_test(&guest, &game.id).await,
            Err(WebError::RelayUnavailable)
        ));
        assert!(host.local_web_game(&game.id).is_err());
        assert!(!lock(&host.inner.access).self_invite.blocks(&stranger));
        host.remove_web_game(&game.id).unwrap();
        host.add_web_game("Test", "127.0.0.1:8080".parse().unwrap())
            .unwrap();
        let web = host.snapshot().web_games.remove(0);
        assert!(matches!(
            host.open_self_test(&guest, &web.id).await,
            Err(WebError::UnknownGame)
        ));
        host.shutdown();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn relay_guest_receives_only_its_split_and_loses_access_on_stop() {
        let (map, _, _relay) = iroh::test_utils::run_relay_server().await.unwrap();
        let ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Custom(map))
            .ca_tls_config(iroh::tls::CaTlsConfig::insecure_skip_verify())
            .bind()
            .await
            .unwrap();
        let wait = Duration::from_secs(10);
        timeout(wait, ep.online()).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let host = HostService::start(ep.clone(), ConfigDir::new(dir.path())).unwrap();
        let guest = host.set_self_invite_enabled(true).unwrap();
        let room = Session::split(vec![guest]).unwrap();
        host.add_split(room.clone()).unwrap();
        let status = host.snapshot();
        assert!(status.friends.is_empty() && !status.enabled);
        let game = &status.web_games[0].id;
        assert!(host.local_web_game(game).is_err());
        let access = host.open_self_test(&guest, game).await.unwrap();
        assert!(host.snapshot().friends.is_empty());
        timeout(wait, async {
            let (send, recv) = access.open().await.unwrap();
            let origin = "spiel-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.gt-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.localhost:54000";
            let mut request = format!("wss://{origin}/pad").into_client_request().unwrap();
            request.headers_mut().insert("origin", format!("https://{origin}").parse().unwrap());
            let (mut socket, _) = client_async(request, tokio::io::join(recv,send)).await.unwrap();
            assert_eq!(socket.next().await.unwrap().unwrap(), Message::text("split:2:guest"));
            socket.send(Message::text("stats")).await.unwrap();
            loop {
                let message = socket.next().await.unwrap().unwrap();
                let text = message.to_text().unwrap();
                if let Some(stats) = text.strip_prefix("stats:") {
                    let stats: serde_json::Value = serde_json::from_str(stats).unwrap();
                    assert_eq!(stats["path"], "relay");
                    assert!(stats["ping"].is_number());
                    assert!(stats.get("remote").is_none());
                    assert_eq!(stats["test"], true);
                    break;
                }
            }
            socket.send(Message::text("apply:balanced")).await.unwrap();
            while socket.next().await.unwrap().unwrap() != Message::text("applied:balanced") {}
            let saved = host.stream_settings().unwrap();
            assert_eq!(saved.resolution, crate::couch::StreamResolution::P720);
            assert_eq!(saved.fps, crate::couch::StreamFps::Fps60);
            assert_eq!(host.snapshot().web_games[0].fps, Some(saved.fps));
            assert!(room.stream_height(0).is_none());
            assert!(room.stream_height(1).is_some());
            room.frame(vec![7]);
            room.slot_frame(0, vec![8]);
            room.slot_frame(1, vec![1,2,3]);
            loop {
                if let Message::Binary(image) = socket.next().await.unwrap().unwrap() {
                    assert_eq!(&image[..], &[1,2,3]);
                    break;
                }
            }
            socket.send(Message::binary(vec![0])).await.unwrap();
            socket.send(Message::binary(vec![1, 16, 7, 0, 20, 0, 0])).await.unwrap();
            while room.slot_input(1) != Some((4097, [7,20,0,0],[0;2])) {
                tokio::task::yield_now().await;
            }
            host.set_self_invite_enabled(false);
            assert!(access.open().await.is_err());
            while room.stream_height(1).is_some() || room.slot_input(1) != Some(Default::default()) {
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        assert!(!room.stopped());
        assert_eq!(host.set_self_invite_enabled(true), Some(guest));
        let next = host.open_self_test(&guest, game).await.unwrap();
        assert!(access.open().await.is_err());
        host.remove_web_game(game).unwrap();
        assert!(next.open().await.is_err());
        assert!(host.open_self_test(&guest, game).await.is_err());
        host.shutdown();
        ep.close().await;
    }
}
