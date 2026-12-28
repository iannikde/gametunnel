//! Zwei vollständig getrennte Instanzen mit lokalen Endpoints, ohne Internet.
mod common;

use common::{local_endpoint, loopback_addr};
use gametunnel_core::{
    ALPN,
    app::GameTunnel,
    chat::{ChatError, ChatStatus},
    config::ConfigDir,
    endpoint::transport_config,
    friend::SessionState,
    relays::RelaySettings,
};
use iroh::{Endpoint, EndpointId, RelayMode, address_lookup::MemoryLookup, endpoint::presets};
use std::time::Duration;

async fn pair(desktop_host: bool) -> (GameTunnel, GameTunnel, tempfile::TempDir) {
    let host_ep = local_endpoint(true).await;
    let lookup = MemoryLookup::new();
    lookup.add_endpoint_info(loopback_addr(&host_ep));
    let friend_ep = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .alpns(vec![ALPN.to_vec()])
        .address_lookup(lookup)
        .transport_config(transport_config())
        .bind()
        .await
        .unwrap();
    start(host_ep, friend_ep, desktop_host)
}

fn start(
    host_ep: Endpoint,
    friend_ep: Endpoint,
    desktop_host: bool,
) -> (GameTunnel, GameTunnel, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let host_dir = ConfigDir::new(dir.path().join("host"));
    let host = if desktop_host {
        GameTunnel::with_desktop_endpoint(host_ep, host_dir, RelaySettings::default(), false)
    } else {
        GameTunnel::with_endpoint(host_ep, host_dir, RelaySettings::default())
    }
    .unwrap();
    let guest = GameTunnel::with_desktop_endpoint(
        friend_ep,
        ConfigDir::new(dir.path().join("guest")),
        RelaySettings::default(),
        false,
    )
    .unwrap();
    host.host
        .set_target_ip(Some("192.0.2.1".parse().unwrap()))
        .unwrap();
    host.host.set_password("geheim").unwrap();
    host.host.set_enabled(true).unwrap();
    guest.friend.add_host(host.id(), Some("geheim")).unwrap();
    (host, guest, dir)
}

async fn wait_for(app: &GameTunnel, id: EndpointId, expected: ChatStatus) {
    tokio::time::timeout(Duration::from_secs(12), async {
        let mut events = app.chat.subscribe();
        while app.chat.status(id) != expected {
            events.recv().await.unwrap();
        }
    })
    .await
    .expect("Chatstatus nicht erreicht");
}

#[tokio::test]
async fn direct_chat_delivers_both_ways_and_never_resyncs_deleted_text() {
    let (a, b, _dir) = pair(true).await;
    wait_for(&a, b.id(), ChatStatus::Direct).await;
    wait_for(&b, a.id(), ChatStatus::Direct).await;
    let mut events = b.chat.subscribe();
    let first = a.chat.send(b.id(), "Los! 🚀".into()).await.unwrap();
    assert!(first.messages[0].mine);
    let incoming = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let change = events.recv().await.unwrap();
            if change.incoming {
                return change;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(incoming.id, a.id().to_string());
    let second = b.chat.send(a.id(), "Gerne".into()).await.unwrap();
    assert_eq!(second.messages[0].text, "Los! 🚀");
    assert!(!second.messages[0].mine);
    assert_eq!(second.messages[1].text, "Gerne");
    let file = a
        .dir
        .path()
        .join("chats")
        .join(format!("{}.gtchat", b.id()));
    for (app, peer) in [(&a, b.id()), (&b, a.id())] {
        let data =
            std::fs::read_to_string(app.dir.path().join("chats").join(format!("{peer}.gtchat")))
                .unwrap();
        assert!(data.starts_with("GTCHAT2:"));
        assert!(!data.contains("Los!") && !data.contains("Gerne"));
    }
    let deleted = a.chat.delete(b.id(), &first.messages[0].id).await.unwrap();
    assert_eq!(deleted.messages.len(), 1);
    assert!(!std::fs::read_to_string(&file).unwrap().contains("Los!"));
    assert_eq!(b.chat.view(a.id()).await.unwrap().messages.len(), 2);
    b.friend.remove_host(&a.id()).unwrap();
    wait_for(&a, b.id(), ChatStatus::Offline).await;
    assert!(a.chat.clear(b.id()).await.unwrap().messages.is_empty());
    assert!(!file.exists());
    assert!(a.chat.send(b.id(), "Hallo".into()).await.is_err());
    assert_eq!(b.chat.view(a.id()).await.unwrap().messages.len(), 2);
    wait_for(&b, a.id(), ChatStatus::Offline).await;
    b.friend.add_host(a.id(), None).unwrap();
    wait_for(&b, a.id(), ChatStatus::Direct).await;
    wait_for(&a, b.id(), ChatStatus::Direct).await;
    b.chat.send(a.id(), "Wieder da".into()).await.unwrap();
    let after = a.chat.view(b.id()).await.unwrap();
    assert_eq!(after.messages.len(), 1);
    assert_eq!(after.messages[0].text, "Wieder da");
    assert_eq!(b.chat.view(a.id()).await.unwrap().messages.len(), 3);
    b.shutdown().await;
    a.shutdown().await;
}

#[tokio::test]
async fn saved_friends_can_chat_while_nobody_hosts() {
    let (a, b, _dir) = pair(true).await;
    wait_for(&b, a.id(), ChatStatus::Direct).await;
    a.host.set_enabled(false).unwrap();
    tokio::time::timeout(
        Duration::from_secs(12),
        b.friend
            .status()
            .wait_for(|s| s.hosts[0].state == SessionState::Present),
    )
    .await
    .expect("Freund nicht wieder da")
    .unwrap();
    wait_for(&a, b.id(), ChatStatus::Direct).await;
    wait_for(&b, a.id(), ChatStatus::Direct).await;
    a.chat.send(b.id(), "Hostest du?".into()).await.unwrap();
    b.chat.send(a.id(), "Gleich!".into()).await.unwrap();
    assert_eq!(a.chat.view(b.id()).await.unwrap().messages.len(), 2);
    b.shutdown().await;
    a.shutdown().await;
}

#[tokio::test]
async fn a_missing_device_key_stops_delivery_without_plaintext_fallback() {
    let (a, b, _dir) = pair(true).await;
    wait_for(&a, b.id(), ChatStatus::Direct).await;
    wait_for(&b, a.id(), ChatStatus::Direct).await;
    a.chat.send(b.id(), "Erste Nachricht".into()).await.unwrap();
    let dir = a.dir.path().join("chats");
    let file = dir.join(format!("{}.gtchat", b.id()));
    let before = std::fs::read(&file).unwrap();
    std::fs::remove_file(dir.join("device.key")).unwrap();
    assert!(matches!(
        a.chat.send(b.id(), "Nicht zustellen".into()).await,
        Err(ChatError::DeviceKey)
    ));
    assert_eq!(b.chat.view(a.id()).await.unwrap().messages.len(), 1);
    assert!(
        b.chat
            .send(a.id(), "Nicht bestätigen".into())
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(file).unwrap(), before);
    assert!(!dir.join("device.key").exists());
    b.shutdown().await;
    a.shutdown().await;
}

#[tokio::test]
async fn no_chat_without_negotiation() {
    let (a, b, _dir) = pair(false).await;
    wait_for(&b, a.id(), ChatStatus::Unsupported).await;
    assert!(matches!(
        b.chat.send(a.id(), "Hallo".into()).await,
        Err(ChatError::Unavailable)
    ));
    assert!(a.host.snapshot().friends[0].online);
    b.shutdown().await;
    a.shutdown().await;
}

#[tokio::test]
async fn chat_can_open_from_both_ends_at_once() {
    let (a, b, _dir) = pair(true).await;
    wait_for(&a, b.id(), ChatStatus::Direct).await;
    wait_for(&b, a.id(), ChatStatus::Direct).await;
    let (left, right) = tokio::join!(
        a.chat.send(b.id(), "A".into()),
        b.chat.send(a.id(), "B".into())
    );
    left.unwrap();
    right.unwrap();
    for (app, id) in [(&a, b.id()), (&b, a.id())] {
        let messages = app.chat.view(id).await.unwrap().messages;
        assert_eq!(messages.len(), 2);
        assert!(messages.iter().any(|m| m.text == "A"));
        assert!(messages.iter().any(|m| m.text == "B"));
    }
    b.shutdown().await;
    a.shutdown().await;
}

#[tokio::test]
async fn relay_only_chat_never_accepts_messages_in_either_direction() {
    use iroh::{EndpointAddr, tls::CaTlsConfig};
    let (map, url, _relay) = iroh::test_utils::run_relay_server().await.unwrap();
    let builder = || {
        Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .relay_mode(RelayMode::Custom(map.clone()))
            .ca_tls_config(CaTlsConfig::insecure_skip_verify())
            .alpns(vec![ALPN.to_vec()])
            .transport_config(transport_config())
    };
    let host = builder().bind().await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), host.online())
        .await
        .unwrap();
    let lookup = MemoryLookup::new();
    lookup.add_endpoint_info(EndpointAddr::new(host.id()).with_relay_url(url));
    let friend = builder().address_lookup(lookup).bind().await.unwrap();
    let (a, b, _dir) = start(host, friend, true);
    wait_for(&a, b.id(), ChatStatus::Relay).await;
    wait_for(&b, a.id(), ChatStatus::Relay).await;
    for (app, id) in [(&a, b.id()), (&b, a.id())] {
        assert!(matches!(
            app.chat.send(id, "Hallo".into()).await,
            Err(ChatError::Unavailable)
        ));
        assert!(app.chat.view(id).await.unwrap().messages.is_empty());
        assert!(!app.dir.path().join("chats").exists());
    }
    assert!(a.host.snapshot().friends[0].online);
    b.shutdown().await;
    a.shutdown().await;
}
