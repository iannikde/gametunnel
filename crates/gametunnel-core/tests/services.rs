//! Host- und Freundes-Dienst zusammen: Anmeldung mit Passwort, Allowlist,
//! Server-Liste, Weiterleitung, Entfernen.
//!
//! Der Host darf Loopback nur für explizit eingeladene Browser-Spiele
//! freigeben. Der TCP/UDP-Datentest nutzt die eigene private LAN-Adresse.

mod common;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use common::{LOCALHOST, loopback_addr, pattern, tcp_roundtrip, udp_roundtrip};
use gametunnel_core::ALPN;
use gametunnel_core::auth::{FriendAuth, derive_password_key};
use gametunnel_core::config::{ConfigDir, HostConfig, save_toml};
use gametunnel_core::control::{
    DenyReason, FriendMessage, HelloAuth, HostMessage, PROTOCOL_VERSION, ServerStatus,
    read_message, write_message,
};
use gametunnel_core::endpoint::transport_config;
use gametunnel_core::friend::{FriendService, FriendStatus, HostView, SessionState};
use gametunnel_core::host::{HostError, HostService, HostStatus};
use gametunnel_core::net::lan_ip;
use gametunnel_core::profile::{CUSTOM_PROFILE_ID, PortSpec};
use gametunnel_core::web::{WebAccess, WebError, WebInvite};
use gametunnel_core::wire::{StreamKind, tcp_stream_header};
use iroh::address_lookup::MemoryLookup;
use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, EndpointId, RelayMode, SecretKey};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;

const TEST_TARGET: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
const WAIT: Duration = Duration::from_secs(15);

fn temp_dir(name: &str) -> ConfigDir {
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "gametunnel-svc-{name}-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    ConfigDir::new(dir)
}

fn rand_suffix() -> String {
    SecretKey::generate().public().fmt_short().to_string()
}

async fn host_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .alpns(vec![ALPN.to_vec()])
        .transport_config(transport_config())
        .bind()
        .await
        .unwrap()
}

async fn friend_endpoint(key: SecretKey, host: &Endpoint) -> Endpoint {
    let lookup = MemoryLookup::new();
    lookup.add_endpoint_info(loopback_addr(host));
    Endpoint::builder(presets::Minimal)
        .secret_key(key)
        .relay_mode(RelayMode::Disabled)
        .address_lookup(lookup)
        .transport_config(transport_config())
        .bind()
        .await
        .unwrap()
}

async fn wait_for<T: Clone>(
    rx: &mut watch::Receiver<T>,
    what: &str,
    pred: impl Fn(&T) -> bool,
) -> T {
    tokio::time::timeout(WAIT, async {
        loop {
            {
                let value = rx.borrow_and_update();
                if pred(&value) {
                    return value.clone();
                }
            }
            rx.changed().await.expect("Dienst läuft");
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Zeitüberschreitung: {what}"))
}

fn host_view<'a>(status: &'a FriendStatus, id: &EndpointId) -> Option<&'a HostView> {
    status.hosts.iter().find(|h| h.id == id.to_string())
}

/// Antwortet ausschließlich auf Anfragen vom eigenen Rechner.
async fn local_echo(ip: IpAddr) -> u16 {
    let tcp = TcpListener::bind((ip, 0)).await.unwrap();
    let port = tcp.local_addr().unwrap().port();
    let udp = UdpSocket::bind((ip, port)).await.unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, peer)) = tcp.accept().await {
            if peer.ip() != ip {
                continue;
            }
            tokio::spawn(async move {
                let (mut r, mut w) = s.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
                let _ = w.shutdown().await;
            });
        }
    });
    tokio::spawn(async move {
        let mut buf = vec![0u8; 65_535];
        while let Ok((n, from)) = udp.recv_from(&mut buf).await {
            if from.ip() == ip {
                let _ = udp.send_to(&buf[..n], from).await;
            }
        }
    });
    port
}

struct Setup {
    host: HostService,
    host_ep: Endpoint,
    port: u16,
}

async fn hosting(password: &str) -> Setup {
    // Ein eigenes UDP-Profil löst keine Statusabfrage an TEST-NET aus.
    let port = UdpSocket::bind((LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    hosting_on(password, TEST_TARGET, vec![PortSpec::udp(port)]).await
}

async fn hosting_on(password: &str, target: IpAddr, ports: Vec<PortSpec>) -> Setup {
    let port = ports[0].port;
    let host_ep = host_endpoint().await;
    let host = HostService::start(host_ep.clone(), temp_dir("host")).unwrap();
    host.set_target_ip(Some(target)).unwrap();
    host.set_password(password).unwrap();
    host.add_server(Some("Testspiel"), CUSTOM_PROFILE_ID, ports)
        .unwrap();
    host.set_enabled(true).unwrap();
    Setup {
        host,
        host_ep,
        port,
    }
}

fn local(view: &HostView, port: u16) -> SocketAddr {
    format!("{}:{port}", view.loopback).parse().unwrap()
}

async fn web_friend(host: &Endpoint) -> (EndpointId, FriendService) {
    let ep = friend_endpoint(SecretKey::generate(), host).await;
    let id = ep.id();
    let friend = FriendService::start_with_web(ep, temp_dir("web-friend")).unwrap();
    friend.add_host(host.id(), Some("geheim")).unwrap();
    wait_for(&mut friend.status(), "online", |s| {
        s.hosts[0].state == SessionState::Online
    })
    .await;
    (id, friend)
}

async fn next_invite(friend: &FriendService, previous: &str) -> WebInvite {
    let status = wait_for(&mut friend.status(), "neue Einladung", |s| {
        s.hosts[0].web_invites.iter().any(|i| i.id != previous)
    })
    .await;
    assert_eq!(status.hosts[0].web_invites.len(), 1);
    status.hosts[0].web_invites[0].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn web_local_preview_works_without_hosting_and_stops_with_the_game() {
    let host = HostService::start(host_endpoint().await, temp_dir("web-preview")).unwrap();
    host.set_enabled(false).unwrap();
    let add = || {
        host.add_web_game("Spiel", "127.0.0.1:5173".parse().unwrap())
            .unwrap();
        host.snapshot().web_games[0].id.clone()
    };
    let id = add();
    let preview = host.local_web_game(&id).unwrap().cancellation();
    assert!(!preview.is_cancelled());
    host.remove_web_game(&id).unwrap();
    assert!(preview.is_cancelled());
    let next = add();
    assert!(host.local_web_game(&id).is_err());
    let preview = host.local_web_game(&next).unwrap().cancellation();
    assert!(!preview.is_cancelled());
    host.shutdown();
    assert!(preview.is_cancelled());
    assert!(host.local_web_game(&next).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn web_only_host_invites_individually_and_revokes_per_game_or_session() {
    let host_ep = host_endpoint().await;
    let host_id = host_ep.id();
    let dir = temp_dir("web-only");
    let host = HostService::start(host_ep.clone(), dir.clone()).unwrap();
    host.set_target_ip(Some(TEST_TARGET)).unwrap();
    host.set_password("geheim").unwrap();
    let target = "127.0.0.1:5173".parse().unwrap();
    host.add_web_game("Kartenspiel", target).unwrap();
    assert_eq!(
        host.add_web_game("Doppelt", target),
        Err(WebError::Duplicate)
    );
    host.set_enabled(true).unwrap();
    let game_id = host.snapshot().web_games[0].id.clone();
    let (a, alice) = web_friend(&host_ep).await;
    let (b, bob) = web_friend(&host_ep).await;
    assert!(host.snapshot().friends.iter().all(|f| f.web_supported));
    assert!(alice.snapshot().hosts[0].servers.is_empty());
    assert!(alice.snapshot().hosts[0].web_invites.is_empty());
    host.invite_web_game(&a, &game_id).unwrap();
    let first = next_invite(&alice, "").await;
    assert_eq!(first.name, "Kartenspiel");
    assert!(bob.snapshot().hosts[0].web_invites.is_empty());
    assert!(bob.web_access(&host_id, &first.id).is_err());
    let access = alice.web_access(&host_id, &first.id).unwrap();
    assert!(!access.cancellation().is_cancelled());

    host.invite_web_game(&b, &game_id).unwrap();
    let other = next_invite(&bob, "").await;
    assert_ne!(other.id, first.id);
    let bob_access = bob.web_access(&host_id, &other.id).unwrap();
    host.invite_web_game(&a, &game_id).unwrap();
    let second = next_invite(&alice, &first.id).await;
    assert!(access.cancellation().is_cancelled());
    assert!(access.open().await.is_err());
    assert!(alice.web_access(&host_id, &first.id).is_err());
    let renewed = alice.web_access(&host_id, &second.id).unwrap();

    host.remove_friend(&a).unwrap();
    tokio::time::timeout(WAIT, renewed.cancellation().cancelled())
        .await
        .unwrap();
    assert_eq!(host.invite_web_game(&a, &game_id), Err(WebError::Offline));
    assert!(!bob_access.cancellation().is_cancelled());
    host.remove_web_game(&game_id).unwrap();
    wait_for(&mut bob.status(), "Spiel entfernt", |s| {
        s.hosts[0].state == SessionState::Online && s.hosts[0].web_invites.is_empty()
    })
    .await;
    assert!(bob_access.cancellation().is_cancelled());
    assert_eq!(
        host.invite_web_game(&b, &game_id),
        Err(WebError::UnknownGame)
    );

    host.add_web_game("Nächste Runde", target).unwrap();
    host.invite_web_game(&b, &host.snapshot().web_games[0].id)
        .unwrap();
    let last = next_invite(&bob, "").await;
    let access = bob.web_access(&host_id, &last.id).unwrap();
    host.set_enabled(false).unwrap();
    tokio::time::timeout(WAIT, access.cancellation().cancelled())
        .await
        .unwrap();
    host.shutdown();
    let restarted = HostService::start(host_endpoint().await, dir).unwrap();
    assert!(restarted.snapshot().web_games.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn web_invites_require_support_and_do_not_grant_raw_tcp() {
    let s = hosting("geheim").await;
    let host_id = s.host_ep.id();
    let ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let key = derive_password_key(&host_id, "geheim").unwrap();
    let (auth, spake) = FriendAuth::start(&key, &ep.id(), &host_id);
    let conn = ep.connect(host_id, ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    send.write_all(&[StreamKind::Control as u8]).await.unwrap();
    let hello = FriendMessage::Hello {
        version: PROTOCOL_VERSION,
        app_version: None,
        name: "Älterer Client".into(),
        auth: HelloAuth::Password { spake },
        web_supported: false,
        chat_supported: false,
        presence_supported: false,
    };
    write_message(&mut send, &hello).await.unwrap();
    let HostMessage::Challenge { spake } = read_message(&mut recv).await.unwrap() else {
        panic!("Rückfrage des Hosts fehlt");
    };
    let (mac, _) = auth.finish(&spake).unwrap();
    write_message(&mut send, &FriendMessage::Confirm { mac })
        .await
        .unwrap();
    let HostMessage::Welcome { servers, .. } = read_message(&mut recv).await.unwrap() else {
        panic!("Willkommen fehlt");
    };
    assert_eq!(servers.len(), 1);
    assert!(!s.host.snapshot().friends[0].web_supported);
    assert_eq!(s.host.snapshot().friends[0].app_version, None);
    s.host
        .add_web_game("Spiel", "127.0.0.1:5173".parse().unwrap())
        .unwrap();
    let game_id = s.host.snapshot().web_games[0].id.clone();
    assert_eq!(
        s.host.invite_web_game(&ep.id(), &game_id),
        Err(WebError::Unsupported)
    );
    let (a, alice) = web_friend(&s.host_ep).await;
    s.host.invite_web_game(&a, &game_id).unwrap();
    let invite = next_invite(&alice, "").await;
    let status = alice.snapshot();
    assert_eq!(status.hosts[0].servers.len(), 1);
    assert_eq!(
        status.hosts[0].servers[0].ports,
        vec![PortSpec::udp(s.port)]
    );

    // Auch mit der Kennung eines anderen Freundes gibt es keinen Zugriff.
    let mut web = vec![StreamKind::Web as u8];
    web.extend_from_slice(invite.id.as_bytes());
    for header in [web, tcp_stream_header(5173).to_vec()] {
        let (mut tx, mut rx) = conn.open_bi().await.unwrap();
        tx.write_all(&header).await.unwrap();
        let response = tokio::time::timeout(WAIT, rx.read_to_end(1024))
            .await
            .unwrap();
        assert!(response.is_err(), "Stream wurde nicht zurückgesetzt");
    }
    // Der ältere Client erhält keine ihm unbekannte Steuernachricht.
    write_message(&mut send, &FriendMessage::Ping)
        .await
        .unwrap();
    assert_eq!(
        read_message::<HostMessage>(&mut recv).await.unwrap(),
        HostMessage::Pong
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn password_login_lists_servers_and_forwards() {
    let password = "Gras-Tisch 42";
    let (s, expected) = match lan_ip() {
        Ok(IpAddr::V4(ip)) if ip.is_private() => {
            let port = local_echo(ip.into()).await;
            let ports = vec![PortSpec::tcp(port), PortSpec::udp(port)];
            (
                hosting_on(password, ip.into(), ports).await,
                ServerStatus::Online,
            )
        }
        _ => (hosting(password).await, ServerStatus::Unknown),
    };
    let friend_ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend = FriendService::start(friend_ep, temp_dir("friend")).unwrap();
    friend.add_host(s.host_ep.id(), Some(password)).unwrap();

    let mut status = friend.status();
    let status = wait_for(&mut status, "online mit Servern", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| {
            h.state == SessionState::Online && h.servers.iter().any(|x| x.status == expected)
        })
    })
    .await;
    let view = host_view(&status, &s.host_ep.id()).unwrap();
    assert_eq!(view.servers.len(), 1);
    assert_eq!(view.servers[0].name, "Testspiel");
    assert_eq!(
        view.servers[0].address,
        format!("{}:{}", view.loopback, s.port)
    );
    assert!(
        view.servers[0].conflicts.is_empty(),
        "{:?}",
        view.servers[0].conflicts
    );

    let addr = local(view, s.port);
    if expected == ServerStatus::Online {
        let data = pattern(100_000, 9);
        assert!(tcp_roundtrip(addr, &data).await.unwrap() == data);
        let client = UdpSocket::bind((addr.ip(), 0)).await.unwrap();
        assert_eq!(
            udp_roundtrip(&client, addr, b"udp ok").await.unwrap(),
            b"udp ok"
        );
    } else {
        assert!(UdpSocket::bind(addr).await.is_err(), "UDP-Listener fehlt");
    }

    let mut host_status = s.host.status();
    let hs: HostStatus = wait_for(&mut host_status, "Freund online", |h| {
        h.friends.iter().any(|f| f.online)
    })
    .await;
    assert_eq!(hs.friends.len(), 1);
    assert!(!hs.friends[0].web_supported);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn wrong_password_asks_again_and_right_one_works() {
    let s = hosting("richtig").await;
    let friend_ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend = FriendService::start(friend_ep, temp_dir("friend")).unwrap();
    friend.add_host(s.host_ep.id(), Some("falsch")).unwrap();

    let mut status = friend.status();
    wait_for(&mut status, "Passwort falsch", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| matches!(&h.state, SessionState::NeedsPassword { reason } if reason == "Passwort falsch"))
    })
    .await;
    assert!(
        s.host.snapshot().friends.is_empty(),
        "nicht in der Allowlist"
    );

    friend.add_host(s.host_ep.id(), Some("richtig")).unwrap();
    wait_for(&mut status, "online nach richtigem Passwort", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| h.state == SessionState::Online)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn password_rotation_during_login_rejects_the_pending_confirmation() {
    let s = hosting("vorher").await;
    let friend = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let host = s.host_ep.id();
    let key = derive_password_key(&host, "vorher").unwrap();
    let (auth, spake) = FriendAuth::start(&key, &friend.id(), &host);
    let conn = friend.connect(host, ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    send.write_all(&[StreamKind::Control as u8]).await.unwrap();
    let hello = FriendMessage::Hello {
        version: PROTOCOL_VERSION,
        app_version: None,
        name: "Testspieler".into(),
        auth: HelloAuth::Password { spake },
        web_supported: false,
        chat_supported: false,
        presence_supported: false,
    };
    write_message(&mut send, &hello).await.unwrap();
    let HostMessage::Challenge { spake } = read_message(&mut recv).await.unwrap() else {
        panic!("Rückfrage des Hosts fehlt");
    };
    let (mac, _) = auth.finish(&spake).unwrap();

    // Die Bestätigung gehört zum alten Passwort und ist noch unterwegs.
    s.host.set_password("nachher").unwrap();
    write_message(&mut send, &FriendMessage::Confirm { mac })
        .await
        .unwrap();
    assert_eq!(
        read_message::<HostMessage>(&mut recv).await.unwrap(),
        HostMessage::Denied {
            reason: DenyReason::PasswordRequired
        }
    );
    assert!(s.host.snapshot().friends.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn unknown_friend_without_password_is_asked_for_one() {
    let s = hosting("geheim").await;
    let friend_ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend = FriendService::start(friend_ep, temp_dir("friend")).unwrap();
    friend.add_host(s.host_ep.id(), None).unwrap();

    let mut status = friend.status();
    wait_for(&mut status, "Passwort nötig", |st| {
        host_view(st, &s.host_ep.id())
            .is_some_and(|h| matches!(h.state, SessionState::NeedsPassword { .. }))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn known_friend_remains_online_and_can_return_after_password_rotation() {
    let s = hosting("geheim").await;
    let key = SecretKey::generate();
    let dir = temp_dir("friend");
    {
        let ep = friend_endpoint(key.clone(), &s.host_ep).await;
        let friend = FriendService::start(ep.clone(), dir.clone()).unwrap();
        friend.add_host(s.host_ep.id(), Some("geheim")).unwrap();
        let mut status = friend.status();
        wait_for(&mut status, "erste Anmeldung", |st| {
            host_view(st, &s.host_ep.id()).is_some_and(|h| h.state == SessionState::Online)
        })
        .await;
        s.host.set_password("neu").unwrap();
        assert!(s.host.snapshot().friends[0].online);
        friend.shutdown();
        assert!(friend.snapshot().hosts.is_empty());
        ep.close().await;
    }
    // Neustart der App: derselbe Schlüssel, derselbe Ordner, kein Passwort.
    let ep = friend_endpoint(key, &s.host_ep).await;
    let friend = FriendService::start(ep, dir).unwrap();
    let mut status = friend.status();
    let st = wait_for(&mut status, "Wiederkehr ohne Passwort", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| h.state == SessionState::Online)
    })
    .await;
    assert_eq!(
        host_view(&st, &s.host_ep.id()).unwrap().name,
        s.host.snapshot().name
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn changing_target_disconnects_the_old_session_before_reconnecting() {
    let s = hosting("geheim").await;
    let ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend = FriendService::start(ep, temp_dir("friend")).unwrap();
    let id = s.host_ep.id();
    friend.add_host(id, Some("geheim")).unwrap();
    let mut status = friend.status();
    let online =
        |st: &FriendStatus| host_view(st, &id).is_some_and(|h| h.state == SessionState::Online);
    let version = Some(env!("CARGO_PKG_VERSION"));
    let first = wait_for(&mut status, "erste Anmeldung", online).await;
    assert_eq!(
        host_view(&first, &id).unwrap().app_version.as_deref(),
        version
    );
    assert_eq!(s.host.snapshot().friends[0].app_version.as_deref(), version);

    let new_target = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 2));
    s.host.set_target_ip(Some(new_target)).unwrap();
    let snapshot = s.host.snapshot();
    assert_eq!(snapshot.target_ip, Some(new_target.to_string()));
    assert_eq!(snapshot.friends.len(), 1);
    assert!(!snapshot.friends[0].online);
    assert_eq!(snapshot.friends[0].app_version, None);
    let offline = wait_for(&mut status, "alte Sitzung getrennt", |st| {
        host_view(st, &id).is_some_and(|h| matches!(h.state, SessionState::Offline { .. }))
    })
    .await;
    assert_eq!(host_view(&offline, &id).unwrap().app_version, None);
    let reconnected = wait_for(&mut status, "neue Sitzung", online).await;
    assert_eq!(
        host_view(&reconnected, &id).unwrap().app_version.as_deref(),
        version
    );
    assert_eq!(s.host.snapshot().friends[0].app_version.as_deref(), version);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn server_list_updates_reach_friend() {
    let s = hosting("geheim").await;
    let friend_ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend = FriendService::start(friend_ep, temp_dir("friend")).unwrap();
    friend.add_host(s.host_ep.id(), Some("geheim")).unwrap();
    let mut status = friend.status();
    wait_for(&mut status, "online", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| h.state == SessionState::Online)
    })
    .await;

    let added = s
        .host
        .add_server(Some("Zweites Spiel"), "factorio", vec![])
        .unwrap();
    wait_for(&mut status, "zweiter Server sichtbar", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| h.servers.len() == 2)
    })
    .await;

    s.host.remove_server(&added.id).unwrap();
    wait_for(&mut status, "zweiter Server weg", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| h.servers.len() == 1)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removed_friend_is_disconnected_and_must_log_in_again() {
    let s = hosting("geheim").await;
    let friend_ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend_id = friend_ep.id();
    let friend = FriendService::start(friend_ep, temp_dir("friend")).unwrap();
    friend.add_host(s.host_ep.id(), Some("geheim")).unwrap();
    let mut status = friend.status();
    wait_for(&mut status, "online", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| h.state == SessionState::Online)
    })
    .await;

    s.host.remove_friend(&friend_id).unwrap();
    wait_for(&mut status, "entfernt", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| {
            h.servers.is_empty() && matches!(h.state, SessionState::NeedsPassword { .. })
        })
    })
    .await;
    assert!(s.host.snapshot().friends.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn reconnect_after_offline_removal_does_not_replay_password() {
    let s = hosting("geheim").await;
    let ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend_id = ep.id();
    let friend = FriendService::start(ep, temp_dir("friend")).unwrap();
    let mut status = friend.status();
    let id = s.host_ep.id();
    friend.add_host(id, Some("geheim")).unwrap();
    wait_for(&mut status, "online", |st| {
        host_view(st, &id).is_some_and(|h| h.state == SessionState::Online)
    })
    .await;
    // Beim Entfernen ist der Freund bereits getrennt und bekommt keine Mitteilung.
    s.host.set_enabled(false).unwrap();
    s.host.remove_friend(&friend_id).unwrap();
    s.host.set_enabled(true).unwrap();
    wait_for(&mut status, "erneute Eingabe nötig", |st| {
        host_view(st, &id).is_some_and(|h| matches!(h.state, SessionState::NeedsPassword { .. }))
    })
    .await;
    assert!(s.host.snapshot().friends.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn disabled_host_refuses_friends() {
    let s = hosting("geheim").await;
    s.host.set_enabled(false).unwrap();
    let friend_ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend = FriendService::start(friend_ep, temp_dir("friend")).unwrap();
    friend.add_host(s.host_ep.id(), Some("geheim")).unwrap();
    let mut status = friend.status();
    wait_for(&mut status, "Host bietet nichts an", |st| {
        host_view(st, &s.host_ep.id())
            .is_some_and(|h| matches!(&h.state, SessionState::Offline { reason } if reason.contains("keine Server")))
    })
    .await;
}

/// Ein gespeicherter Freund und ein Host, der gerade nicht mehr hostet.
async fn present_friend(s: &Setup) -> (EndpointId, FriendService) {
    let (id, friend) = web_friend(&s.host_ep).await;
    s.host.set_enabled(false).unwrap();
    wait_for(&mut friend.status(), "nur anwesend", |st| {
        st.hosts[0].state == SessionState::Present
    })
    .await;
    (id, friend)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn saved_friends_see_each_other_online_without_hosting() {
    let s = hosting("geheim").await;
    let host_id = s.host_ep.id();
    s.host
        .add_web_game("Spiel", "127.0.0.1:5173".parse().unwrap())
        .unwrap();
    let game = s.host.snapshot().web_games[0].id.clone();
    let (id, friend) = present_friend(&s).await;

    // Beide sehen sich, aber der Host gibt dem Freund nichts.
    let seen = s.host.snapshot().friends[0].clone();
    assert!(seen.online && seen.web_supported);
    let view = friend.snapshot().hosts[0].clone();
    assert!(view.servers.is_empty() && view.web_invites.is_empty());
    assert_eq!(view.name, s.host.snapshot().name);
    assert_eq!(
        s.host.invite_web_game(&id, &game),
        Err(WebError::NotHosting)
    );
    let seats = gametunnel_core::couch::Session::split(vec![id]).unwrap();
    assert_eq!(s.host.add_split(seats), Err(WebError::NotHosting));

    // Änderungen ohne Hosten trennen niemanden und verraten nichts.
    s.host.set_name("Neuer Name").unwrap();
    s.host
        .add_server(Some("Geheim"), CUSTOM_PROFILE_ID, vec![PortSpec::udp(4242)])
        .unwrap();
    assert!(s.host.snapshot().friends[0].online);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let view = friend.snapshot().hosts[0].clone();
    assert_eq!(view.state, SessionState::Present);
    assert!(view.servers.is_empty());

    // Erst mit dem Hosten kommen Serverliste und Einladungen.
    s.host.set_enabled(true).unwrap();
    let mut status = friend.status();
    let hosting = wait_for(&mut status, "Host hostet", |st| {
        st.hosts[0].state == SessionState::Online
    })
    .await;
    assert_eq!(hosting.hosts[0].servers.len(), 2);
    s.host.invite_web_game(&id, &game).unwrap();
    let invite = next_invite(&friend, "").await;
    let access = friend.web_access(&host_id, &invite.id).unwrap();

    s.host.set_enabled(false).unwrap();
    tokio::time::timeout(WAIT, access.cancellation().cancelled())
        .await
        .unwrap();
    let paused = wait_for(&mut status, "wieder nur anwesend", |st| {
        st.hosts[0].state == SessionState::Present
    })
    .await;
    assert!(paused.hosts[0].servers.is_empty() && paused.hosts[0].web_invites.is_empty());
    assert!(friend.web_access(&host_id, &invite.id).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn present_friend_can_be_invited_to_couch_as_soon_as_hosting_starts() {
    use gametunnel_core::couch::{CouchMode, Session};
    let s = hosting("geheim").await;
    let (id, friend) = present_friend(&s).await;
    s.host.set_enabled(true).unwrap();
    wait_for(&mut s.host.status(), "Gast wieder da", |h| {
        h.friends[0].online && h.friends[0].web_supported
    })
    .await;
    s.host.add_couch(Session::new(CouchMode::Window)).unwrap();
    let round = s.host.snapshot().web_games[0].id.clone();
    s.host.invite_web_game(&id, &round).unwrap();
    next_invite(&friend, "").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removing_a_present_friend_ends_the_friendship_at_once() {
    let s = hosting("geheim").await;
    let (id, friend) = present_friend(&s).await;
    s.host.remove_friend(&id).unwrap();
    wait_for(&mut friend.status(), "entfernt", |st| {
        matches!(st.hosts[0].state, SessionState::NeedsPassword { .. })
    })
    .await;
    assert!(s.host.snapshot().friends.is_empty());
}

/// Meldet sich als bekannter Freund an und liest die Antwort des Hosts.
async fn raw_login(ep: &Endpoint, host: EndpointId, presence: bool) -> (Connection, HostMessage) {
    let conn = ep.connect(host, ALPN).await.unwrap();
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    send.write_all(&[StreamKind::Control as u8]).await.unwrap();
    let hello = FriendMessage::Hello {
        version: PROTOCOL_VERSION,
        app_version: None,
        name: "Max".into(),
        auth: HelloAuth::Known,
        web_supported: true,
        chat_supported: false,
        presence_supported: presence,
    };
    write_message(&mut send, &hello).await.unwrap();
    let answer = tokio::time::timeout(WAIT, read_message(&mut recv))
        .await
        .unwrap()
        .unwrap();
    // Der Steuerkanal bleibt offen, sonst endet die Sitzung.
    tokio::spawn(async move {
        let _keep = (send, recv);
        std::future::pending::<()>().await
    });
    (conn, answer)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn presence_needs_a_saved_friend_and_never_opens_a_port() {
    let s = hosting("geheim").await;
    let host_id = s.host_ep.id();
    let key = SecretKey::generate();
    let ep = friend_endpoint(key, &s.host_ep).await;
    let friend = FriendService::start(ep.clone(), temp_dir("friend")).unwrap();
    friend.add_host(host_id, Some("geheim")).unwrap();
    wait_for(&mut friend.status(), "online", |st| {
        st.hosts[0].state == SessionState::Online
    })
    .await;
    friend.shutdown();
    s.host.set_enabled(false).unwrap();

    let refused = HostMessage::Denied {
        reason: DenyReason::NotHosting,
    };
    // Ältere Freunde und Fremde erfahren weiterhin nur, dass nichts angeboten wird.
    assert_eq!(raw_login(&ep, host_id, false).await.1, refused);
    let stranger = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    assert_eq!(raw_login(&stranger, host_id, true).await.1, refused);
    assert!(!s.host.snapshot().friends[0].online);

    let (conn, answer) = raw_login(&ep, host_id, true).await;
    let HostMessage::Welcome {
        servers,
        presence_only,
        ..
    } = answer
    else {
        panic!("Willkommen fehlt: {answer:?}");
    };
    assert!(presence_only && servers.is_empty());
    assert!(s.host.snapshot().friends[0].online);
    // Einen selbst geöffneten Tunnel nimmt der Host ohne Hosten nicht an.
    let (mut tx, mut rx) = conn.open_bi().await.unwrap();
    tx.write_all(&tcp_stream_header(s.port)).await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(500), rx.read_to_end(16))
            .await
            .map_or(true, |answer| answer.is_err())
    );
    // Beim Einschalten endet auch diese Sitzung, statt Rechte zu erben.
    s.host.set_enabled(true).unwrap();
    tokio::time::timeout(WAIT, conn.closed()).await.unwrap();
}

#[tokio::test]
async fn legacy_loopback_host_stays_paused_until_corrected() {
    let dir = temp_dir("legacy");
    let config = HostConfig {
        target_ip: Some(LOCALHOST),
        enabled: true,
        ..Default::default()
    };
    save_toml(&dir.host(), &config).unwrap();
    let host = HostService::start(host_endpoint().await, dir).unwrap();
    let status = host.snapshot();
    assert!(status.target_ip_fixed);
    assert_eq!(status.target_ip, None);
    assert!(matches!(
        host.set_enabled(true),
        Err(HostError::InvalidTarget)
    ));
    host.set_target_ip(Some(TEST_TARGET)).unwrap();
    assert_eq!(host.snapshot().target_ip, Some(TEST_TARGET.to_string()));
}

#[tokio::test]
async fn host_rejects_loopback_without_changing_the_previous_target() {
    let host = HostService::start(host_endpoint().await, temp_dir("host")).unwrap();
    host.set_target_ip(Some(TEST_TARGET)).unwrap();
    for ip in ["127.0.0.1", "127.0.0.2", "::1", "::ffff:127.0.0.1"] {
        assert!(matches!(
            host.set_target_ip(Some(ip.parse().unwrap())),
            Err(HostError::InvalidTarget)
        ));
        assert_eq!(host.snapshot().target_ip, Some(TEST_TARGET.to_string()));
    }
}

#[tokio::test]
async fn host_rejects_overlapping_ports() {
    let host_ep = host_endpoint().await;
    let host = HostService::start(host_ep, temp_dir("host")).unwrap();
    host.add_server(None, "satisfactory", vec![]).unwrap();
    let err = host.add_server(None, "terraria", vec![]).unwrap_err();
    assert!(err.to_string().contains("TCP 7777"), "{err}");
}

type PadSocket = tokio_tungstenite::WebSocketStream<
    tokio::io::Join<iroh::endpoint::RecvStream, iroh::endpoint::SendStream>,
>;

async fn couch_socket(access: &WebAccess, path: &str) -> PadSocket {
    use tokio_tungstenite::{client_async, tungstenite::client::IntoClientRequest};
    let (writer, reader) = access.open().await.unwrap();
    let name = "spiel-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.gt-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.localhost:54000";
    let mut request = format!("wss://{name}{path}").into_client_request().unwrap();
    request
        .headers_mut()
        .insert("origin", format!("https://{name}").parse().unwrap());
    tokio::time::timeout(WAIT, client_async(request, tokio::io::join(reader, writer)))
        .await
        .unwrap()
        .unwrap()
        .0
}

async fn open_pad(access: &WebAccess, path: &str, expected: &str) -> PadSocket {
    use futures_util::StreamExt;
    use tokio_tungstenite::tungstenite::Message;
    let mut socket = couch_socket(access, path).await;
    let role = tokio::time::timeout(WAIT, socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(role, Message::text(expected));
    socket
}

/// Eine zweite Spielart auf demselben Kontrollkanal als Synchronisationspunkt.
/// Die neue Liste muss genau dieses Spiel enthalten, keine automatische Einladung.
async fn assert_no_couch_invite(host: &HostService, id: &EndpointId, friend: &FriendService) {
    host.add_web_game("Probe", "127.0.0.1:5173".parse().unwrap())
        .unwrap();
    let game = host.snapshot().web_games.last().unwrap().id.clone();
    host.invite_web_game(id, &game).unwrap();
    let status = wait_for(&mut friend.status(), "Probe", |s| {
        s.hosts[0].web_invites.iter().any(|i| i.name == "Probe")
    })
    .await;
    assert_eq!(status.hosts[0].web_invites.len(), 1);
    host.remove_web_game(&game).unwrap();
    wait_for(&mut friend.status(), "Einladung zurückgezogen", |s| {
        s.hosts[0].web_invites.is_empty()
    })
    .await;
}

async fn assert_stream_closed(mut socket: PadSocket) {
    use futures_util::StreamExt;
    tokio::time::timeout(WAIT, async {
        while let Some(Ok(message)) = socket.next().await {
            if message.is_close() {
                break;
            }
        }
    })
    .await
    .unwrap();
}

/// Führt das Bild eines Testfensters und einen Gastcontroller über zwei echte
/// GameTunnel-Dienste. Keine Fensterfreigabe und kein Treiber im Testprozess.
#[tokio::test]
async fn couch_is_exclusive_and_relays_frames_and_one_gamepad() {
    use futures_util::{SinkExt, StreamExt};
    use gametunnel_core::couch::{CouchMode, Session};
    use tokio_tungstenite::tungstenite::Message;

    let ep = host_endpoint().await;
    let host = HostService::start(ep.clone(), temp_dir("couch")).unwrap();
    host.set_target_ip(Some(TEST_TARGET)).unwrap();
    host.set_password("geheim").unwrap();
    let room = Session::new(CouchMode::Window);
    host.add_couch(room.clone()).unwrap();
    assert_eq!(
        host.add_couch(Session::new(CouchMode::Pong)),
        Err(WebError::CouchBusy)
    );
    host.set_enabled(true).unwrap();
    let id = host.snapshot().web_games[0].id.clone();
    assert!(host.local_web_game(&id).is_err());
    let (a, alice) = web_friend(&ep).await;
    let (b, bob) = web_friend(&ep).await;
    host.invite_web_game(&a, &id).unwrap();
    let invite = next_invite(&alice, "").await;
    assert_eq!(host.invite_web_game(&b, &id), Err(WebError::GuestBusy));
    let me = host.set_self_invite_enabled(true).unwrap();
    assert!(matches!(
        host.open_self_test(&me, &id).await,
        Err(WebError::GuestBusy)
    ));
    assert!(bob.web_access(&ep.id(), &invite.id).is_err());
    let access = alice.web_access(&ep.id(), &invite.id).unwrap();
    let mut socket = open_pad(&access, "/pad", "window:guest").await;
    let frame = vec![0xff, 0xd8, 0xff, 0xd9];
    tokio::time::timeout(WAIT, async {
        loop {
            room.frame(frame.clone());
            let next = socket.next().await.unwrap().unwrap();
            if next.is_binary() {
                assert_eq!(next, Message::binary(frame.clone()));
                break;
            }
        }
        socket.send(Message::binary(vec![0])).await.unwrap();
        socket
            .send(Message::binary(vec![1, 16, 7, 0, 20, 0, 0]))
            .await
            .unwrap();
        while room.input() != Some((4097, [7, 20, 0, 0], [0; 2])) {
            tokio::task::yield_now().await;
        }
        socket
            .send(Message::binary(vec![
                193, 16, 7, 0, 20, 0, 1, 128, 255, 127, 253, 85,
            ]))
            .await
            .unwrap();
        while room.input() != Some((4289, [7, 20, -32767, 32767], [253, 85])) {
            tokio::task::yield_now().await;
        }
        host.remove_friend(&a).unwrap();
        while room.input() != Some(Default::default()) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    host.invite_web_game(&b, &id).unwrap();
    let other = next_invite(&bob, "").await;
    let granted = bob.web_access(&ep.id(), &other.id).unwrap();
    let mut guest = open_pad(&granted, "/pad", "window:guest").await;
    // Vor der Freigabe und dem Ticket bleibt der Tonkanal gesperrt.
    assert_stream_closed(couch_socket(&granted, "/sound").await).await;
    let sound = tokio::time::timeout(WAIT, async {
        room.audio(vec![25; 480]);
        let key = loop {
            let text = guest.next().await.unwrap().unwrap().into_text().unwrap();
            if let Some(key) = text.strip_prefix("audio:") {
                break key.to_owned();
            }
        };
        let mut sound = couch_socket(&granted, "/sound").await;
        sound.send(Message::text(key)).await.unwrap();
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        loop {
            tokio::select! {
                _ = tick.tick() => room.audio(vec![-2;480]),
                data = sound.next() => {
                    assert_eq!(data.unwrap().unwrap(), Message::binary([254, 255].repeat(480)));
                    break sound;
                }
            }
        }
    })
    .await
    .unwrap();
    host.remove_web_game(&id).unwrap();
    assert_stream_closed(sound).await;
    assert!(room.stopped());
    assert!(room.input().is_none());
    tokio::time::timeout(WAIT, granted.cancellation().cancelled())
        .await
        .unwrap();
    assert_stream_closed(guest).await;
    assert!(granted.open().await.is_err());
    let fresh = Session::new(CouchMode::Window);
    host.add_couch(fresh.clone()).unwrap();
    let next = host.snapshot().web_games[0].id.clone();
    assert_ne!(id, next);
    assert_no_couch_invite(&host, &b, &bob).await;
    assert_eq!(host.invite_web_game(&b, &id), Err(WebError::UnknownGame));
    host.invite_web_game(&b, &next).unwrap();
    let renewed = next_invite(&bob, &other.id).await;
    assert!(bob.web_access(&ep.id(), &other.id).is_err());
    let access = bob.web_access(&ep.id(), &renewed.id).unwrap();
    let mut guest = open_pad(&access, "/pad", "window:guest").await;
    guest.send(Message::text("stats")).await.unwrap();
    tokio::time::timeout(WAIT, async {
        loop {
            let frame = guest.next().await.unwrap().unwrap();
            if let Some(stats) = frame.to_text().unwrap().strip_prefix("stats:") {
                let info: serde_json::Value = serde_json::from_str(stats).unwrap();
                assert_eq!(info["path"], "direct");
                assert_eq!(info["test"], false);
                assert!(info["ping"].is_number());
                assert_eq!(info["fps"], "30");
                break;
            }
        }
    })
    .await
    .unwrap();
    // Ein echter Gast darf auch mit aktivierter Selbsteinladung beim Host
    // ausschließlich seine Werte lesen, keine Qualität für die Runde setzen.
    guest.send(Message::text("apply:balanced")).await.unwrap();
    assert_stream_closed(guest).await;
    assert_eq!(host.stream_settings().unwrap(), Default::default());
    assert_eq!(fresh.fps(), Default::default());
    let guest = open_pad(&access, "/pad", "window:guest").await;
    host.set_enabled(false).unwrap();
    assert!(fresh.stopped());
    assert_stream_closed(guest).await;
    assert!(host.snapshot().web_games.is_empty());
    host.shutdown();
    ep.close().await;
}

async fn take_picture(socket: &mut PadSocket, expected: &[u8]) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    loop {
        if let Message::Binary(bytes) = socket.next().await.unwrap().unwrap() {
            assert_eq!(bytes.as_ref(), expected);
            socket.send(Message::binary(vec![0])).await.unwrap();
            return;
        }
    }
}

/// Zwei echte WebSocket-Upgrades auf verschiedenen, angemeldeten Verbindungen.
/// Ein dritter Freund hat eine Verbindung zum Host, aber keinen Platz.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn split_seats_isolate_frames_and_pads_and_survive_reconnect() {
    use futures_util::{SinkExt, StreamExt};
    use gametunnel_core::couch::{CouchMode, Session};
    use tokio_tungstenite::tungstenite::Message;

    let ep = host_endpoint().await;
    let host = HostService::start(ep.clone(), temp_dir("split")).unwrap();
    host.set_target_ip(Some(TEST_TARGET)).unwrap();
    host.set_password("geheim").unwrap();
    host.set_enabled(true).unwrap();
    let (a, alice) = web_friend(&ep).await;
    let (b, bob) = web_friend(&ep).await;
    let (c, carol) = web_friend(&ep).await;
    let offline = SecretKey::generate().public();
    let invalid = Session::split(vec![a, offline]).unwrap();
    assert_eq!(host.add_split(invalid), Err(WebError::Offline));
    assert!(host.snapshot().web_games.is_empty());
    assert!(alice.snapshot().hosts[0].web_invites.is_empty());

    let room = Session::split_with_views(vec![a, b], vec![b]).unwrap();
    host.add_split(room.clone()).unwrap();
    assert_eq!(
        host.add_couch(Session::new(CouchMode::Window)),
        Err(WebError::CouchBusy)
    );
    let games = host.snapshot().web_games;
    assert_eq!(games.len(), 1);
    let id = &games[0].id;
    assert_eq!(games[0].couch, Some(CouchMode::Split));
    assert_eq!(
        games[0].split_guests,
        Some(vec![a.to_string(), b.to_string()])
    );
    assert_eq!(host.invite_web_game(&c, id), Err(WebError::Unassigned));
    assert!(carol.snapshot().hosts[0].web_invites.is_empty());
    assert_no_couch_invite(&host, &a, &alice).await;
    host.invite_web_game(&a, id).unwrap();
    let first = next_invite(&alice, "").await;
    assert_no_couch_invite(&host, &b, &bob).await;
    host.invite_web_game(&b, id).unwrap();
    let other = next_invite(&bob, "").await;
    assert_eq!(first.name, "Split-Screen · Spieler 2");
    assert_eq!(other.name, "Split-Screen · Spieler 3");
    assert_ne!(first.id, other.id);
    assert!(bob.web_access(&ep.id(), &first.id).is_err());
    assert!(alice.web_access(&ep.id(), &other.id).is_err());
    assert!(carol.web_access(&ep.id(), &first.id).is_err());
    let left = alice.web_access(&ep.id(), &first.id).unwrap();
    let right = bob.web_access(&ep.id(), &other.id).unwrap();
    // Ein Gast kann seinen Platz weder per URL wechseln noch doppelt besetzen.
    let mut one = open_pad(&left, "/pad?slot=2", "split:2:guest").await;
    let mut two = open_pad(&right, "/pad?slot=0", "split:3:guest").await;
    drop(open_pad(&left, "/pad", "full").await);
    // Auflösung ändern, während dieselben beiden Steuerkanäle geöffnet sind.
    use gametunnel_core::couch::StreamResolution;
    let active = host.snapshot().web_games[0].clone();
    assert_eq!(active.resolution, Some(StreamResolution::P1080));
    use gametunnel_core::couch::StreamFps;
    assert_eq!(active.fps, Some(StreamFps::Fps30));
    for next in [StreamFps::Fps60, StreamFps::Fps15] {
        host.set_couch_fps(&active.id, next).unwrap();
        assert_eq!(room.fps(), next);
        assert_eq!(host.snapshot().web_games[0].fps, Some(next));
    }
    assert_eq!(active.full_guests, Some(vec![b.to_string()]));
    assert_eq!(room.full_window_slots(), [false, true]);
    assert_eq!(room.stream_height(1), Some(1080));
    host.set_couch_resolution(&active.id, StreamResolution::P720)
        .unwrap();
    assert_eq!(
        host.snapshot().web_games[0].resolution,
        Some(StreamResolution::P720)
    );
    assert_eq!(room.stream_height(1), Some(720));
    assert_eq!(room.stream_height(2), Some(720));
    assert!(
        host.set_couch_resolution("unbekannt", StreamResolution::P360)
            .is_err()
    );
    tokio::time::timeout(WAIT, async {
        room.slot_frame(0, vec![42]);
        room.frame(vec![43]);
        room.slot_frame(1, vec![1, 2, 3]);
        room.slot_frame(2, vec![4, 5, 6]);
        take_picture(&mut one, &[1, 2, 3]).await;
        take_picture(&mut two, &[4, 5, 6]).await;
        one.send(Message::binary(vec![1, 16, 7, 0, 20, 0, 0]))
            .await
            .unwrap();
        two.send(Message::binary(vec![2, 32, 8, 0, 21, 0, 0]))
            .await
            .unwrap();
        while room.slot_input(1) != Some((4097, [7, 20, 0, 0], [0; 2]))
            || room.slot_input(2) != Some((8194, [8, 21, 0, 0], [0; 2]))
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    alice.remove_host(&ep.id()).unwrap();
    wait_for(&mut host.status(), "Gast getrennt", |s| {
        s.friends.iter().any(|f| f.id == a.to_string() && !f.online)
    })
    .await;
    assert!(left.cancellation().is_cancelled());
    assert!(!right.cancellation().is_cancelled());
    assert_eq!(host.invite_web_game(&c, id), Err(WebError::Unassigned));
    alice.add_host(ep.id(), None).unwrap();
    wait_for(&mut alice.status(), "Erneut verbunden", |s| {
        s.hosts[0].state == SessionState::Online
    })
    .await;
    assert!(alice.snapshot().hosts[0].web_invites.is_empty());
    host.invite_web_game(&a, id).unwrap();
    let renewed = next_invite(&alice, &first.id).await;
    assert_eq!(renewed.name, first.name);
    let again = alice.web_access(&ep.id(), &renewed.id).unwrap();
    let mut new_socket = open_pad(&again, "/pad", "split:2:guest").await;
    assert_eq!(room.slot_input(1), Some(Default::default()));
    tokio::time::timeout(WAIT, async {
        // Bis zur Antwort auf den Ping darf noch kein altes Bild ankommen.
        new_socket
            .send(Message::Ping(vec![7].into()))
            .await
            .unwrap();
        loop {
            let item = new_socket.next().await.unwrap().unwrap();
            assert!(!item.is_binary());
            if item.is_pong() {
                break;
            }
        }
        room.slot_frame(1, vec![7, 8, 9]);
        take_picture(&mut new_socket, &[7, 8, 9]).await;
        room.slot_frame(2, vec![10, 11, 12]);
        take_picture(&mut two, &[10, 11, 12]).await;
    })
    .await
    .unwrap();

    assert!(host.local_web_game(id).is_err());
    assert_eq!(room.stream_height(0), None);
    room.stop();
    room.set_status("Aufnahme beendet".into());
    assert!(host.local_web_game(id).is_err());
    assert_eq!(host.couch_status(id).unwrap(), "Aufnahme beendet");
    assert_eq!(host.invite_web_game(&a, id), Err(WebError::UnknownGame));
    for (index, access) in [(1, again), (2, right)] {
        assert_eq!(room.slot_input(index), None);
        tokio::time::timeout(WAIT, access.cancellation().cancelled())
            .await
            .unwrap();
        assert!(access.open().await.is_err());
    }
    assert_stream_closed(new_socket).await;
    assert_stream_closed(two).await;
    host.remove_web_game(id).unwrap();
    assert!(host.snapshot().web_games.is_empty());

    let fresh = Session::split(vec![a, b]).unwrap();
    host.add_split(fresh.clone()).unwrap();
    let next = host.snapshot().web_games[0].id.clone();
    assert_ne!(id, &next);
    assert_eq!(host.invite_web_game(&b, id), Err(WebError::UnknownGame));
    assert_no_couch_invite(&host, &b, &bob).await;
    host.invite_web_game(&b, &next).unwrap();
    let invited = next_invite(&bob, &other.id).await;
    assert!(bob.web_access(&ep.id(), &other.id).is_err());
    let access = bob.web_access(&ep.id(), &invited.id).unwrap();
    let guest = open_pad(&access, "/pad", "split:3:guest").await;
    host.set_enabled(false).unwrap();
    assert!(fresh.stopped());
    assert_stream_closed(guest).await;
    assert!(host.snapshot().web_games.is_empty());
    host.shutdown();
    ep.close().await;
}
