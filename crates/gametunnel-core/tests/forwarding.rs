//! Weiterleitung über zwei iroh-Endpoints im selben Prozess, mit lokalen
//! Echo-Servern für TCP und UDP.

mod common;

use std::time::Duration;

use common::*;
use gametunnel_core::profile::PortSpec;
use gametunnel_core::wire::{DatagramHeader, FlowId, StreamKind, encode_datagram};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::timeout;

const IDLE: Duration = Duration::from_secs(120);

#[tokio::test]
async fn tcp_echo_through_tunnel() {
    let (server_port, _server) = tcp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::tcp(server_port)], IDLE).await;
    let local = tunnel.listen_tcp(server_port).await;

    let reply = tcp_roundtrip(local, b"hallo host").await.unwrap();
    assert_eq!(reply, b"hallo host");
}

#[tokio::test]
async fn tcp_large_transfer_arrives_complete() {
    let (server_port, _server) = tcp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::tcp(server_port)], IDLE).await;
    let local = tunnel.listen_tcp(server_port).await;

    let data = pattern(4 * 1024 * 1024, 7);
    let reply = tcp_roundtrip(local, &data).await.unwrap();
    assert_eq!(reply.len(), data.len());
    assert!(reply == data, "Daten verändert");
}

#[tokio::test]
async fn tcp_parallel_connections_stay_separate() {
    let (server_port, _server) = tcp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::tcp(server_port)], IDLE).await;
    let local = tunnel.listen_tcp(server_port).await;

    let tasks: Vec<_> = (0..20u8)
        .map(|i| {
            tokio::spawn(async move {
                let data = pattern(64 * 1024, i);
                let reply = tcp_roundtrip(local, &data).await.unwrap();
                assert!(reply == data, "Verbindung {i} vermischt");
            })
        })
        .collect();
    for t in tasks {
        t.await.unwrap();
    }
}

#[tokio::test]
async fn tcp_port_not_allowed_is_closed_without_data() {
    let (server_port, _server) = tcp_echo_server().await;
    // Freigegeben ist ein anderer Port als der des Echo-Servers.
    let mut tunnel = Tunnel::local([PortSpec::tcp(server_port.wrapping_add(1))], IDLE).await;
    let local = tunnel.listen_tcp(server_port).await;

    let reply = tcp_roundtrip(local, b"darf nicht durch").await;
    assert!(reply.map(|r| r.is_empty()).unwrap_or(true));
}

#[tokio::test]
async fn tcp_without_host_connection_is_closed() {
    use gametunnel_core::forward::friend::FriendTunnel;
    use tokio::net::TcpListener;

    let (_tx, rx) = tokio::sync::watch::channel(None);
    let friend = FriendTunnel::new(rx);
    let listener = TcpListener::bind((LOCALHOST, 0)).await.unwrap();
    let local = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { friend.serve_tcp(listener, 1).await });

    let reply = tokio::time::timeout(Duration::from_secs(5), tcp_roundtrip(local, b"x"))
        .await
        .expect("Verbindung wird sofort geschlossen");
    assert!(reply.map(|r| r.is_empty()).unwrap_or(true));
    task.abort();
}

#[tokio::test]
async fn udp_echo_through_tunnel() {
    let (server_port, _server) = udp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::udp(server_port)], IDLE).await;
    let local = tunnel.listen_udp(server_port).await;

    let client = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
    for i in 0..50u8 {
        let data = pattern(900, i);
        let reply = udp_roundtrip(&client, local, &data).await.unwrap();
        assert_eq!(reply, data);
    }
}

#[tokio::test]
async fn udp_players_get_only_their_own_replies() {
    let (server_port, _server) = udp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::udp(server_port)], IDLE).await;
    let local = tunnel.listen_udp(server_port).await;

    let players: Vec<UdpSocket> = bind_players(3).await;
    for round in 0..10u8 {
        for (i, p) in players.iter().enumerate() {
            let data = format!("spieler {i} runde {round}").into_bytes();
            let reply = udp_roundtrip(p, local, &data).await.unwrap();
            assert_eq!(reply, data);
        }
    }
    assert_eq!(tunnel.friend.udp_flow_count(), 3);
}

async fn bind_players(n: usize) -> Vec<UdpSocket> {
    let mut sockets = Vec::new();
    for _ in 0..n {
        sockets.push(UdpSocket::bind((LOCALHOST, 0)).await.unwrap());
    }
    sockets
}

#[tokio::test]
async fn udp_oversized_packet_goes_over_stream() {
    let (server_port, _server) = udp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::udp(server_port)], IDLE).await;
    let local = tunnel.listen_udp(server_port).await;
    let max = tunnel
        .friend_conn
        .max_datagram_size()
        .expect("Datagramme an");

    let client = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
    let data = pattern(max + 2000, 3);
    let reply = udp_roundtrip(&client, local, &data).await.unwrap();
    assert_eq!(reply, data);
}

#[tokio::test]
async fn udp_port_not_allowed_gets_no_reply() {
    let (server_port, _server) = udp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::tcp(server_port)], IDLE).await;
    let local = tunnel.listen_udp(server_port).await;

    let client = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
    client.send_to(b"nur tcp frei", local).await.unwrap();
    let mut buf = [0u8; 64];
    let reply = tokio::time::timeout(Duration::from_millis(800), client.recv_from(&mut buf)).await;
    assert!(reply.is_err(), "UDP darf nicht durch");
}

#[tokio::test]
async fn revoking_a_port_stops_new_traffic() {
    let (server_port, _server) = tcp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::tcp(server_port)], IDLE).await;
    let local = tunnel.listen_tcp(server_port).await;
    assert_eq!(tcp_roundtrip(local, b"vorher").await.unwrap(), b"vorher");

    tunnel.allowed.replace(Default::default());
    let reply = tcp_roundtrip(local, b"nachher").await;
    assert!(reply.map(|r| r.is_empty()).unwrap_or(true));
}

#[tokio::test]
async fn regranting_tcp_does_not_restore_an_open_connection() {
    let (port, _server) = tcp_echo_server().await;
    let spec = PortSpec::tcp(port);
    let mut tunnel = Tunnel::local([spec], IDLE).await;
    let local = tunnel.listen_tcp(port).await;
    let mut tcp = TcpStream::connect(local).await.unwrap();
    tcp.write_u8(42).await.unwrap();
    assert_eq!(tcp.read_u8().await.unwrap(), 42);

    // Kein await dazwischen: Auch ein sehr kurzer Entzug muss wirken.
    tunnel.allowed.replace(Default::default());
    tunnel.allowed.replace([spec].into());
    timeout(Duration::from_secs(3), tcp.read_u8())
        .await
        .expect("alte TCP-Verbindung bleibt offen")
        .expect_err("Daten nach Entzug");
    assert_eq!(tcp_roundtrip(local, b"neu").await.unwrap(), b"neu");
}

#[tokio::test]
async fn ending_a_session_closes_tcp_even_when_the_port_stays_allowed() {
    let (port, _server) = tcp_echo_server().await;
    let mut tunnel = Tunnel::local([PortSpec::tcp(port)], IDLE).await;
    let local = tunnel.listen_tcp(port).await;
    let mut tcp = TcpStream::connect(local).await.unwrap();
    tcp.write_u8(42).await.unwrap();
    assert_eq!(tcp.read_u8().await.unwrap(), 42);

    tunnel.session.cancel();
    timeout(Duration::from_secs(3), tcp.read_u8())
        .await
        .expect("TCP-Verbindung bleibt nach Sitzungsende offen")
        .expect_err("Daten nach Sitzungsende");
}

#[tokio::test]
async fn regranting_udp_does_not_restore_an_old_reply_path() {
    let server = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
    let port = server.local_addr().unwrap().port();
    let spec = PortSpec::udp(port);
    let mut tunnel = Tunnel::local([spec], IDLE).await;
    let local = tunnel.listen_udp(port).await;
    let client = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
    let mut buf = [0; 4096];
    // Den ersten Stream erst nach dem Entzug beenden. Am zweiten erkennt
    // der Test, dass der Host den ersten bereits angenommen hat.
    let mut pending = tunnel.friend_conn.open_uni().await.unwrap();
    let header = DatagramHeader {
        port,
        flow: FlowId(99),
    };
    pending
        .write_all(&[StreamKind::UdpOversize as u8])
        .await
        .unwrap();
    pending
        .write_all(&encode_datagram(header, b"alt"))
        .await
        .unwrap();
    client.send_to(&[0; 4096], local).await.unwrap();
    let (_, old) = timeout(Duration::from_secs(3), server.recv_from(&mut buf))
        .await
        .unwrap()
        .unwrap();

    tunnel.allowed.replace(Default::default());
    tunnel.allowed.replace([spec].into());
    let _ = pending.finish();
    server.send_to(&[1; 4096], old).await.unwrap();
    assert!(
        timeout(Duration::from_millis(500), client.recv_from(&mut buf))
            .await
            .is_err()
    );

    client.send_to(b"neu", local).await.unwrap();
    let (n, new) = timeout(Duration::from_secs(3), server.recv_from(&mut buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&buf[..n], b"neu");
    server.send_to(b"ok", new).await.unwrap();
    let (n, _) = timeout(Duration::from_secs(3), client.recv_from(&mut buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&buf[..n], b"ok");
}

#[tokio::test]
async fn idle_udp_flows_expire() {
    let (server_port, _server) = udp_echo_server().await;
    let idle = Duration::from_millis(300);
    let mut tunnel = Tunnel::local([PortSpec::udp(server_port)], idle).await;
    let local = tunnel.listen_udp(server_port).await;

    let client = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
    udp_roundtrip(&client, local, b"einmal").await.unwrap();
    assert_eq!(tunnel.friend.udp_flow_count(), 1);

    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tunnel.friend.udp_flow_count() > 0 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "Zuordnung verfällt nicht"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Nach dem Verfall entsteht beim nächsten Paket eine neue Zuordnung.
    assert_eq!(
        udp_roundtrip(&client, local, b"wieder").await.unwrap(),
        b"wieder"
    );
}
