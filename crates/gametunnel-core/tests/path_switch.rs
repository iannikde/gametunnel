//! Prüfpunkt 3 im Kleinen: Wegwechsel Relay → direkt mitten im Verkehr.
//!
//! Ein lokaler Relay-Server (iroh `test-utils`) vermittelt den ersten Weg.
//! Der Freund kennt vom Host nur die Relay-Adresse, die Verbindung beginnt
//! also über das Relay und wechselt nach dem Hole Punching auf direkt.
//! Eine TCP-Verbindung und ein UDP-Strom laufen dabei durch und dürfen
//! nicht abreißen.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use common::*;
use gametunnel_core::ALPN;
use gametunnel_core::endpoint::transport_config;
use gametunnel_core::paths::{PathKind, current_path, watch_path_switches};
use gametunnel_core::profile::PortSpec;
use iroh::endpoint::presets;
use iroh::tls::CaTlsConfig;
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayMode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};

async fn relay_endpoint(relay_map: RelayMap, accept: bool) -> Endpoint {
    let alpns = if accept { vec![ALPN.to_vec()] } else { vec![] };
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Custom(relay_map))
        .ca_tls_config(CaTlsConfig::insecure_skip_verify())
        .alpns(alpns)
        .transport_config(transport_config())
        .bind()
        .await
        .expect("Endpoint bindet")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_to_direct_switch_keeps_tcp_and_udp_running() {
    let (relay_map, relay_url, _relay) = iroh::test_utils::run_relay_server().await.unwrap();
    let host_ep = relay_endpoint(relay_map.clone(), true).await;
    host_ep.online().await;
    let friend_ep = relay_endpoint(relay_map, false).await;
    let addr = EndpointAddr::new(host_ep.id()).with_relay_url(relay_url);

    let (tcp_port, _tcp_server) = tcp_echo_server().await;
    let (udp_port, _udp_server) = udp_echo_server().await;
    let mut tunnel = Tunnel::over(
        friend_ep,
        host_ep,
        addr,
        [PortSpec::tcp(tcp_port), PortSpec::udp(udp_port)],
        Duration::from_secs(120),
    )
    .await;
    let tcp_local = tunnel.listen_tcp(tcp_port).await;
    let udp_local = tunnel.listen_udp(udp_port).await;

    let first = current_path(&tunnel.friend_conn).expect("ein Weg ist gewählt");
    assert_eq!(first.kind, PathKind::Relay, "Start über das Relay");

    let direct = Arc::new(AtomicBool::new(false));
    let switches = Arc::new(AtomicU32::new(0));
    {
        let (direct, switches) = (direct.clone(), switches.clone());
        tokio::spawn(watch_path_switches(tunnel.friend_conn.clone(), move |s| {
            eprintln!(
                "Wegwechsel nach {:?}: {:?} → {} ({})",
                s.after, s.from, s.to, s.remote
            );
            switches.fetch_add(1, Ordering::Relaxed);
            if s.to == PathKind::Direct {
                direct.store(true, Ordering::Relaxed);
            }
        }));
    }

    // UDP: alle 10 ms ein Paket mit Laufnummer, Antworten zählen.
    let udp_client = Arc::new(UdpSocket::bind((LOCALHOST, 0)).await.unwrap());
    let udp_sent = Arc::new(AtomicU32::new(0));
    let udp_received = Arc::new(AtomicU32::new(0));
    let udp_after_switch = Arc::new(AtomicU32::new(0));
    let udp_sender = {
        let (client, sent) = (udp_client.clone(), udp_sent.clone());
        tokio::spawn(async move {
            let mut seq = 0u32;
            loop {
                if client.send_to(&seq.to_be_bytes(), udp_local).await.is_ok() {
                    sent.fetch_add(1, Ordering::Relaxed);
                }
                seq = seq.wrapping_add(1);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
    };
    let udp_receiver = {
        let (client, received, after, direct) = (
            udp_client.clone(),
            udp_received.clone(),
            udp_after_switch.clone(),
            direct.clone(),
        );
        tokio::spawn(async move {
            let mut buf = [0u8; 16];
            while client.recv_from(&mut buf).await.is_ok() {
                received.fetch_add(1, Ordering::Relaxed);
                if direct.load(Ordering::Relaxed) {
                    after.fetch_add(1, Ordering::Relaxed);
                }
            }
        })
    };

    // TCP: eine Verbindung, Blöcke mit Laufnummer hin und zurück, bis nach dem
    // Wechsel noch 100 Blöcke durch sind.
    let mut tcp = TcpStream::connect(tcp_local).await.unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut chunks_after_switch = 0;
    let mut max_gap = Duration::ZERO;
    let mut last = Instant::now();
    let mut seq = 0u32;
    while chunks_after_switch < 100 {
        assert!(
            Instant::now() < deadline,
            "kein Wechsel auf direkt innerhalb von 30 s"
        );
        let chunk = pattern(8 * 1024, seq as u8);
        tcp.write_all(&chunk).await.unwrap();
        let mut back = vec![0u8; chunk.len()];
        tcp.read_exact(&mut back).await.expect("TCP reißt nicht ab");
        assert!(back == chunk, "Block {seq} verändert");
        max_gap = max_gap.max(last.elapsed());
        last = Instant::now();
        seq += 1;
        if direct.load(Ordering::Relaxed) {
            chunks_after_switch += 1;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // UDP noch kurz weiterlaufen lassen.
    tokio::time::sleep(Duration::from_millis(500)).await;
    udp_sender.abort();
    tokio::time::sleep(Duration::from_millis(200)).await;
    udp_receiver.abort();

    let sent = udp_sent.load(Ordering::Relaxed);
    let received = udp_received.load(Ordering::Relaxed);
    let loss = 1.0 - received as f64 / sent.max(1) as f64;
    eprintln!(
        "TCP: {seq} Blöcke, längste Pause {max_gap:?}. UDP: {received}/{sent} zurück ({:.1} % Verlust), {} nach dem Wechsel. Wechsel: {}",
        loss * 100.0,
        udp_after_switch.load(Ordering::Relaxed),
        switches.load(Ordering::Relaxed)
    );
    assert_eq!(
        current_path(&tunnel.friend_conn).unwrap().kind,
        PathKind::Direct
    );
    assert!(
        udp_after_switch.load(Ordering::Relaxed) > 0,
        "UDP läuft nach dem Wechsel weiter"
    );
    assert!(loss < 0.05, "UDP-Verlust zu hoch: {:.1} %", loss * 100.0);
    assert!(
        max_gap < Duration::from_secs(2),
        "TCP-Ruckler zu lang: {max_gap:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_only_connection_forwards_tcp_and_udp() {
    let (relay_map, relay_url, _relay) = iroh::test_utils::run_relay_server().await.unwrap();
    let host_ep = relay_endpoint(relay_map.clone(), true).await;
    host_ep.online().await;
    // Ohne eigene IP-Wege bleibt dem Freund nur das Relay.
    let friend_ep = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Custom(relay_map))
        .ca_tls_config(CaTlsConfig::insecure_skip_verify())
        .clear_ip_transports()
        .transport_config(transport_config())
        .bind()
        .await
        .unwrap();
    let addr = EndpointAddr::new(host_ep.id()).with_relay_url(relay_url);

    let (tcp_port, _tcp_server) = tcp_echo_server().await;
    let (udp_port, _udp_server) = udp_echo_server().await;
    let mut tunnel = Tunnel::over(
        friend_ep,
        host_ep,
        addr,
        [PortSpec::tcp(tcp_port), PortSpec::udp(udp_port)],
        Duration::from_secs(120),
    )
    .await;
    let tcp_local = tunnel.listen_tcp(tcp_port).await;
    let udp_local = tunnel.listen_udp(udp_port).await;

    let data = pattern(512 * 1024, 1);
    assert!(tcp_roundtrip(tcp_local, &data).await.unwrap() == data);
    let client = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
    for i in 0..20u8 {
        let packet = pattern(1000, i);
        assert_eq!(
            udp_roundtrip(&client, udp_local, &packet).await.unwrap(),
            packet
        );
    }
    assert_eq!(
        current_path(&tunnel.friend_conn).unwrap().kind,
        PathKind::Relay
    );
}
