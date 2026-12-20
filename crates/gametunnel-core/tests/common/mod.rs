//! Gemeinsame Helfer für die Integrationstests: iroh-Endpoints im selben
//! Prozess, Echo-Server und ein aufgebauter Tunnel.

#![allow(dead_code)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use gametunnel_core::forward::friend::FriendTunnel;
use gametunnel_core::forward::host::{HostForwarder, PortGrants};
use gametunnel_core::profile::PortSpec;
use gametunnel_core::{ALPN, endpoint::transport_config};
use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

pub const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// Endpoint ohne Relays und ohne Adresssuche, nur direkt über Loopback.
pub async fn local_endpoint(accept: bool) -> Endpoint {
    let alpns = if accept { vec![ALPN.to_vec()] } else { vec![] };
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .alpns(alpns)
        .transport_config(transport_config())
        .bind()
        .await
        .expect("Endpoint bindet")
}

/// Adresse eines lokalen Endpoints über 127.0.0.1.
pub fn loopback_addr(ep: &Endpoint) -> EndpointAddr {
    let addrs = ep
        .bound_sockets()
        .into_iter()
        .filter(|a| a.is_ipv4())
        .map(|a| TransportAddr::Ip(SocketAddr::new(LOCALHOST, a.port())));
    EndpointAddr::from_parts(ep.id(), addrs)
}

/// Verbindet zwei Endpoints und gibt (Freund-Seite, Host-Seite) zurück.
pub async fn connect_pair(
    friend: &Endpoint,
    host: &Endpoint,
    addr: EndpointAddr,
) -> (Connection, Connection) {
    let accept = async {
        let incoming = host.accept().await.expect("Host nimmt an");
        incoming.await.expect("Handshake")
    };
    let connect = async { friend.connect(addr, ALPN).await.expect("Freund verbindet") };
    let (friend_conn, host_conn) = tokio::join!(connect, accept);
    (friend_conn, host_conn)
}

/// TCP-Echo-Server auf 127.0.0.1, gibt den Port zurück.
pub async fn tcp_echo_server() -> (u16, JoinHandle<()>) {
    let listener = TcpListener::bind((LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let (mut r, mut w) = stream.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
                let _ = w.shutdown().await;
            });
        }
    });
    (port, task)
}

/// UDP-Echo-Server auf 127.0.0.1, gibt den Port zurück.
pub async fn udp_echo_server() -> (u16, JoinHandle<()>) {
    let socket = UdpSocket::bind((LOCALHOST, 0)).await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        let mut buf = vec![0u8; 65_535];
        loop {
            let Ok((n, from)) = socket.recv_from(&mut buf).await else {
                return;
            };
            let _ = socket.send_to(&buf[..n], from).await;
        }
    });
    (port, task)
}

/// Ein aufgebauter Tunnel mit lokalen Listenern beim Freund.
pub struct Tunnel {
    pub friend_ep: Endpoint,
    pub host_ep: Endpoint,
    pub friend_conn: Connection,
    pub host_conn: Connection,
    pub friend: FriendTunnel,
    pub allowed: PortGrants,
    pub session: CancellationToken,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
    }
}

impl Tunnel {
    /// Baut einen Tunnel zwischen zwei lokalen Endpoints auf.
    pub async fn local(allowed: impl IntoIterator<Item = PortSpec>, udp_idle: Duration) -> Self {
        let host_ep = local_endpoint(true).await;
        let friend_ep = local_endpoint(false).await;
        let addr = loopback_addr(&host_ep);
        Self::over(friend_ep, host_ep, addr, allowed, udp_idle).await
    }

    /// Baut einen Tunnel über gegebene Endpoints und Host-Adresse auf.
    pub async fn over(
        friend_ep: Endpoint,
        host_ep: Endpoint,
        addr: EndpointAddr,
        allowed: impl IntoIterator<Item = PortSpec>,
        udp_idle: Duration,
    ) -> Self {
        let (friend_conn, host_conn) = connect_pair(&friend_ep, &host_ep, addr).await;
        let grants = PortGrants::default();
        grants.replace(allowed.into_iter().collect());
        let host = HostForwarder::with_udp_idle(LOCALHOST, grants.clone(), udp_idle);
        let (_conn_tx, conn_rx) = watch::channel(Some(friend_conn.clone()));
        let friend = FriendTunnel::with_udp_idle(conn_rx, udp_idle);
        let session = CancellationToken::new();
        let mut tasks = Vec::new();
        {
            let session = session.clone();
            let host_conn = host_conn.clone();
            tasks.push(tokio::spawn(async move {
                host.serve_until(host_conn, session).await;
            }));
        }
        {
            let friend = friend.clone();
            let friend_conn = friend_conn.clone();
            tasks.push(tokio::spawn(async move {
                // Der Sender muss leben, solange der Tunnel läuft.
                let _keep = _conn_tx;
                friend.pump(&friend_conn).await;
            }));
        }
        {
            let friend = friend.clone();
            tasks.push(tokio::spawn(async move { friend.sweep_idle().await }));
        }
        Self {
            friend_ep,
            host_ep,
            friend_conn,
            host_conn,
            friend,
            allowed: grants,
            session,
            tasks,
        }
    }

    /// Öffnet beim Freund einen TCP-Listener für `remote_port`, gibt die lokale Adresse zurück.
    pub async fn listen_tcp(&mut self, remote_port: u16) -> SocketAddr {
        let listener = TcpListener::bind((LOCALHOST, 0)).await.unwrap();
        let local = listener.local_addr().unwrap();
        let friend = self.friend.clone();
        self.tasks.push(tokio::spawn(async move {
            friend.serve_tcp(listener, remote_port).await
        }));
        local
    }

    /// Öffnet beim Freund einen UDP-Socket für `remote_port`, gibt die lokale Adresse zurück.
    pub async fn listen_udp(&mut self, remote_port: u16) -> SocketAddr {
        let socket = Arc::new(UdpSocket::bind((LOCALHOST, 0)).await.unwrap());
        let local = socket.local_addr().unwrap();
        let friend = self.friend.clone();
        self.tasks.push(tokio::spawn(async move {
            friend.serve_udp(socket, remote_port).await
        }));
        local
    }
}

/// Schickt `data` über TCP an `addr` und liest die Antwort bis EOF.
pub async fn tcp_roundtrip(addr: SocketAddr, data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut stream = tokio::net::TcpStream::connect(addr).await?;
    let (mut r, mut w) = stream.split();
    let write = async {
        w.write_all(data).await?;
        w.shutdown().await
    };
    let read = async {
        let mut out = Vec::new();
        r.read_to_end(&mut out).await?;
        Ok::<_, std::io::Error>(out)
    };
    let (wr, out) = tokio::join!(write, read);
    wr?;
    out
}

/// Schickt ein UDP-Paket und wartet auf die Antwort.
pub async fn udp_roundtrip(
    socket: &UdpSocket,
    to: SocketAddr,
    data: &[u8],
) -> std::io::Result<Vec<u8>> {
    socket.send_to(data, to).await?;
    let mut buf = vec![0u8; 65_535];
    let (n, _) = tokio::time::timeout(Duration::from_secs(5), socket.recv_from(&mut buf))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "keine UDP-Antwort"))??;
    buf.truncate(n);
    Ok(buf)
}

/// Erzeugt reproduzierbare Testdaten.
pub fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}
