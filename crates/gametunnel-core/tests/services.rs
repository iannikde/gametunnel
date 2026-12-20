//! Host- und Freundes-Dienst zusammen: Anmeldung mit Passwort, Allowlist,
//! Server-Liste, Weiterleitung, Entfernen.
//!
//! Die „Spielserver“ laufen auf [::1], damit sie sich auf macOS nicht mit den
//! Listenern des Freundes auf 127.0.0.1 in die Quere kommen.

mod common;

use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use common::{loopback_addr, pattern, tcp_roundtrip, udp_roundtrip};
use gametunnel_core::ALPN;
use gametunnel_core::config::ConfigDir;
use gametunnel_core::control::ServerStatus;
use gametunnel_core::endpoint::transport_config;
use gametunnel_core::friend::{FriendService, FriendStatus, HostView, SessionState};
use gametunnel_core::host::{HostService, HostStatus};
use gametunnel_core::profile::{CUSTOM_PROFILE_ID, PortSpec};
use iroh::address_lookup::MemoryLookup;
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointId, RelayMode, SecretKey};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;

const V6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);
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

/// Echo-Server für TCP und UDP auf [::1] mit demselben Port.
async fn v6_echo() -> u16 {
    let tcp = TcpListener::bind((V6, 0)).await.unwrap();
    let port = tcp.local_addr().unwrap().port();
    let udp = UdpSocket::bind((V6, port)).await.unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = tcp.accept().await {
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
            let _ = udp.send_to(&buf[..n], from).await;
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
    let port = v6_echo().await;
    let host_ep = host_endpoint().await;
    let host = HostService::start(host_ep.clone(), temp_dir("host")).unwrap();
    host.set_target_ip(Some(V6)).unwrap();
    host.set_password(password).unwrap();
    host.add_server(
        Some("Testspiel"),
        CUSTOM_PROFILE_ID,
        vec![PortSpec::tcp(port), PortSpec::udp(port)],
    )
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn password_login_lists_servers_and_forwards() {
    let s = hosting("Gras-Tisch 42").await;
    let friend_ep = friend_endpoint(SecretKey::generate(), &s.host_ep).await;
    let friend = FriendService::start(friend_ep, temp_dir("friend")).unwrap();
    friend
        .add_host(s.host_ep.id(), Some("Gras-Tisch 42"))
        .unwrap();

    let mut status = friend.status();
    let status = wait_for(&mut status, "online mit Servern", |st| {
        host_view(st, &s.host_ep.id()).is_some_and(|h| {
            h.state == SessionState::Online
                && h.servers.iter().any(|x| x.status == ServerStatus::Online)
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
    let data = pattern(100_000, 9);
    assert!(tcp_roundtrip(addr, &data).await.unwrap() == data);
    let client = UdpSocket::bind((addr.ip(), 0)).await.unwrap();
    assert_eq!(
        udp_roundtrip(&client, addr, b"udp ok").await.unwrap(),
        b"udp ok"
    );

    let mut host_status = s.host.status();
    let hs: HostStatus = wait_for(&mut host_status, "Freund online", |h| {
        h.friends.iter().any(|f| f.online)
    })
    .await;
    assert_eq!(hs.friends.len(), 1);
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
async fn second_time_needs_no_password() {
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
        friend.shutdown();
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
        host_view(st, &s.host_ep.id())
            .is_some_and(|h| matches!(h.state, SessionState::NeedsPassword { .. }))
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

#[tokio::test]
async fn host_rejects_overlapping_ports() {
    let host_ep = host_endpoint().await;
    let host = HostService::start(host_ep, temp_dir("host")).unwrap();
    host.add_server(None, "satisfactory", vec![]).unwrap();
    let err = host.add_server(None, "terraria", vec![]).unwrap_err();
    assert!(err.to_string().contains("TCP 7777"), "{err}");
}
