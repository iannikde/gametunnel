//! Weiterleitung über zwei iroh-Endpoints im selben Prozess, mit lokalen
//! Echo-Servern für TCP und UDP.

mod common;

use std::time::Duration;

use common::*;
use gametunnel_core::profile::PortSpec;
use tokio::net::UdpSocket;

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

    tunnel.allowed.send_replace(Default::default());
    let reply = tcp_roundtrip(local, b"nachher").await;
    assert!(reply.map(|r| r.is_empty()).unwrap_or(true));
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
