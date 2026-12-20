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

/// So oft wird neu aufgebaut, wenn die Verbindung schon vor dem Verkehr direkt ist.
const ATTEMPTS: u32 = 5;

/// Ergebnis eines Versuchs.
enum Attempt {
    /// Der Verkehr lief über das Relay an und nach dem Wechsel direkt weiter.
    SwitchedDuringTraffic,
    /// Das Hole Punching war fertig, bevor Verkehr unterwegs war: nichts zu prüfen.
    DirectBeforeTraffic,
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relay_to_direct_switch_keeps_tcp_and_udp_running() {
    for attempt in 1..=ATTEMPTS {
        match switch_during_traffic().await {
            Attempt::SwitchedDuringTraffic => return,
            Attempt::DirectBeforeTraffic => {
                eprintln!("Versuch {attempt}: schon vor dem Verkehr direkt, neuer Aufbau");
            }
        }
    }
    // Auf manchen Rechnern (oft Windows) ist das Hole Punching über localhost
    // schon mit dem Verbindungsaufbau fertig. Dann lässt sich der Wechsel im
    // laufenden Verkehr hier nicht erzeugen; iroh bietet keinen Schalter, der
    // es verzögert. Maßgeblich bleibt Prüfpunkt 3 an echten Rechnern.
    eprintln!(
        "Wechsel im laufenden Verkehr nicht prüfbar: {ATTEMPTS}-mal schon vor dem Verkehr direkt"
    );
}

/// Ein Versuch: Tunnel über das Relay aufbauen, Verkehr starten, durch den
/// Wechsel auf direkt hindurch weiterlaufen lassen und dann auswerten.
async fn switch_during_traffic() -> Attempt {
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

    let conn = tunnel.friend_conn.clone();
    let on_direct = move || current_path(&conn).map(|p| p.kind) == Some(PathKind::Direct);

    // Nur zum Mitlesen; ob der Weg schon direkt ist, fragt der Test selbst ab
    // und setzt dann `direct` für den UDP-Empfänger.
    let switches = Arc::new(AtomicU32::new(0));
    {
        let switches = switches.clone();
        tokio::spawn(watch_path_switches(tunnel.friend_conn.clone(), move |s| {
            eprintln!(
                "Wegwechsel nach {:?}: {:?} → {} ({})",
                s.after, s.from, s.to, s.remote
            );
            switches.fetch_add(1, Ordering::Relaxed);
        }));
    }
    let direct = Arc::new(AtomicBool::new(false));

    // TCP-Verbindung öffnen und den ersten Block abschicken. Ist der Weg dann
    // noch das Relay, ist der Verkehr unterwegs, wenn der Wechsel kommt (so
    // wie im Spiel, das sich verbindet, bevor das Hole Punching fertig ist).
    let mut tcp = TcpStream::connect(tcp_local).await.unwrap();
    let mut seq = 0u32;
    let mut chunk = pattern(8 * 1024, seq as u8);
    tcp.write_all(&chunk).await.unwrap();
    if on_direct() {
        return Attempt::DirectBeforeTraffic;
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

    // TCP: Blöcke mit Laufnummer hin und zurück, bis nach dem Wechsel noch
    // 100 Blöcke durch sind.
    let deadline = Instant::now() + Duration::from_secs(30);
    let (mut chunks_on_relay, mut chunks_after_switch) = (0u32, 0u32);
    let mut max_gap = Duration::ZERO;
    let mut last = Instant::now();
    loop {
        let mut back = vec![0u8; chunk.len()];
        tcp.read_exact(&mut back).await.expect("TCP reißt nicht ab");
        assert!(back == chunk, "Block {seq} verändert");
        max_gap = max_gap.max(last.elapsed());
        last = Instant::now();
        if on_direct() {
            direct.store(true, Ordering::Relaxed);
            chunks_after_switch += 1;
        } else {
            chunks_on_relay += 1;
        }
        if chunks_after_switch >= 100 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "kein Wechsel auf direkt innerhalb von 30 s"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
        seq += 1;
        chunk = pattern(8 * 1024, seq as u8);
        tcp.write_all(&chunk).await.unwrap();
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
        "TCP: {} Blöcke, {chunks_on_relay} davon ganz über das Relay, längste Pause {max_gap:?}. UDP: {received}/{sent} zurück ({:.1} % Verlust), {} nach dem Wechsel. Wechsel: {}",
        seq + 1,
        loss * 100.0,
        udp_after_switch.load(Ordering::Relaxed),
        switches.load(Ordering::Relaxed)
    );
    assert!(on_direct(), "bleibt direkt");
    assert!(
        udp_after_switch.load(Ordering::Relaxed) > 0,
        "UDP läuft nach dem Wechsel weiter"
    );
    assert!(loss < 0.05, "UDP-Verlust zu hoch: {:.1} %", loss * 100.0);
    assert!(
        max_gap < Duration::from_secs(2),
        "TCP-Ruckler zu lang: {max_gap:?}"
    );
    Attempt::SwitchedDuringTraffic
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
