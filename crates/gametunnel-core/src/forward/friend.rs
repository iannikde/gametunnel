//! Freundes-Seite: lokale Listener auf 127.0.0.N, alles geht zum Host.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use iroh::endpoint::{Connection, ConnectionError};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tracing::debug;

use super::{
    Activity, DEFAULT_UDP_IDLE, MAX_UDP_FLOWS_PER_PEER, is_transient_udp_error, read_oversize,
    send_udp, splice_tcp,
};
use crate::wire::{DatagramHeader, FlowId, MAX_UDP_PAYLOAD, decode_datagram, tcp_stream_header};

/// Leitet lokale Verbindungen über die jeweils aktuelle Verbindung zum Host.
///
/// Die Listener bleiben bestehen, auch wenn die Verbindung zum Host neu
/// aufgebaut wird. Ohne Verbindung werden TCP-Verbindungen sofort
/// geschlossen und UDP-Pakete verworfen.
#[derive(Clone)]
pub struct FriendTunnel {
    conn: watch::Receiver<Option<Connection>>,
    flows: Arc<FriendFlows>,
    udp_idle: Duration,
}

impl FriendTunnel {
    pub fn new(conn: watch::Receiver<Option<Connection>>) -> Self {
        Self::with_udp_idle(conn, DEFAULT_UDP_IDLE)
    }

    pub fn with_udp_idle(conn: watch::Receiver<Option<Connection>>, udp_idle: Duration) -> Self {
        Self {
            conn,
            flows: Arc::new(FriendFlows::default()),
            udp_idle,
        }
    }

    fn current(&self) -> Option<Connection> {
        self.conn.borrow().clone()
    }

    /// Nimmt lokale TCP-Verbindungen an und leitet sie an `remote_port` beim Host.
    pub async fn serve_tcp(&self, listener: TcpListener, remote_port: u16) {
        let cancel = CancellationToken::new();
        let _guard = cancel.clone().drop_guard();
        loop {
            match listener.accept().await {
                Ok((tcp, peer)) => {
                    let this = self.clone();
                    let cancel = cancel.clone();
                    tokio::spawn(async move {
                        tokio::select! {
                            biased;
                            _ = cancel.cancelled() => {}
                            _ = this.forward_tcp(tcp, peer, remote_port) => {}
                        }
                    });
                }
                Err(e) => {
                    debug!("TCP-Listener Port {remote_port}: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }

    async fn forward_tcp(&self, tcp: TcpStream, peer: SocketAddr, remote_port: u16) {
        let Some(conn) = self.current() else {
            debug!("TCP von {peer} abgewiesen: keine Verbindung zum Host");
            return;
        };
        let (mut send, mut recv) = match conn.open_bi().await {
            Ok(pair) => pair,
            Err(e) => {
                debug!("Stream zum Host nicht möglich: {e}");
                return;
            }
        };
        if let Err(e) = send.write_all(&tcp_stream_header(remote_port)).await {
            debug!("Stream-Kopf nicht gesendet: {e}");
            return;
        }
        debug!("TCP {peer} → Host-Port {remote_port}");
        if let Err(e) = splice_tcp(tcp, &mut send, &mut recv).await {
            debug!("TCP {peer} beendet: {e}");
        }
    }

    /// Nimmt lokale UDP-Pakete an und leitet sie an `remote_port` beim Host.
    pub async fn serve_udp(&self, socket: Arc<UdpSocket>, remote_port: u16) {
        let _guard = ListenerFlows {
            flows: &self.flows,
            socket: &socket,
        };
        let mut buf = vec![0u8; MAX_UDP_PAYLOAD];
        loop {
            let (n, client) = match socket.recv_from(&mut buf).await {
                Ok(r) => r,
                Err(e) if is_transient_udp_error(&e) => continue,
                Err(e) => {
                    debug!("UDP-Listener Port {remote_port}: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let Some(conn) = self.current() else { continue };
            let Some(flow) = self.flows.flow_for(remote_port, client, &socket) else {
                continue;
            };
            let header = DatagramHeader {
                port: remote_port,
                flow,
            };
            send_udp(&conn, header, &buf[..n]).await;
        }
    }

    /// Nimmt UDP-Antworten des Hosts an und gibt sie an die Spieler weiter.
    /// Läuft, bis die Verbindung endet.
    pub async fn pump(&self, conn: &Connection) -> ConnectionError {
        let cancel = CancellationToken::new();
        let _guard = cancel.clone().drop_guard();
        let datagrams = async {
            loop {
                match conn.read_datagram().await {
                    Ok(datagram) => self.deliver(&datagram).await,
                    Err(e) => return e,
                }
            }
        };
        let oversize = async {
            loop {
                let recv = match conn.accept_uni().await {
                    Ok(recv) => recv,
                    Err(e) => return e,
                };
                let this = self.clone();
                let cancel = cancel.clone();
                tokio::spawn(async move {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => {}
                        result = read_oversize(recv) => match result {
                            Ok(data) => this.deliver(&data).await,
                            Err(e) => debug!("großes UDP-Paket unlesbar: {e}"),
                        },
                    }
                });
            }
        };
        tokio::select! {
            e = datagrams => e,
            e = oversize => e,
        }
    }

    async fn deliver(&self, datagram: &Bytes) {
        let Ok((header, payload)) = decode_datagram(datagram) else {
            debug!("ungültiges Datagramm vom Host");
            return;
        };
        let Some((socket, client)) = self.flows.lookup(header) else {
            debug!("Antwort für unbekannte UDP-Zuordnung {}", header.flow.0);
            return;
        };
        if let Err(e) = socket.send_to(&payload, client).await {
            debug!("UDP an Spieler {client}: {e}");
        }
    }

    /// Entfernt UDP-Zuordnungen ohne Verkehr, solange die Sitzung lebt.
    pub async fn sweep_idle(&self) {
        let period = self.udp_idle.min(Duration::from_secs(30));
        let mut conn = self.conn.clone();
        loop {
            tokio::select! {
                _ = tokio::time::sleep(period) => self.flows.sweep(self.udp_idle),
                Err(_) = conn.changed() => return,
            }
        }
    }

    /// Zahl der aktiven UDP-Zuordnungen (für Anzeige und Tests).
    pub fn udp_flow_count(&self) -> usize {
        self.flows.lock().by_flow.len()
    }
}

struct FriendFlow {
    socket: Arc<UdpSocket>,
    client: SocketAddr,
    port: u16,
    activity: Activity,
}

#[derive(Default)]
struct FlowTable {
    by_src: HashMap<(u16, SocketAddr), FlowId>,
    by_flow: HashMap<FlowId, FriendFlow>,
}

impl FlowTable {
    fn retain(&mut self, keep: impl Fn(&FriendFlow) -> bool) {
        self.by_flow.retain(|_, flow| keep(flow));
        self.by_src.retain(|_, id| self.by_flow.contains_key(id));
    }
}

/// Ein beendeter Listener darf seinen Port nicht über alte Zuordnungen belegen.
struct ListenerFlows<'a> {
    flows: &'a FriendFlows,
    socket: &'a Arc<UdpSocket>,
}

impl Drop for ListenerFlows<'_> {
    fn drop(&mut self) {
        self.flows
            .lock()
            .retain(|flow| !Arc::ptr_eq(&flow.socket, self.socket));
    }
}

/// UDP-Zuordnungen beim Freund: jeder lokale Absender bekommt eine Kennung.
#[derive(Default)]
struct FriendFlows {
    next: AtomicU32,
    table: Mutex<FlowTable>,
}

impl FriendFlows {
    fn lock(&self) -> std::sync::MutexGuard<'_, FlowTable> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn flow_for(&self, port: u16, client: SocketAddr, socket: &Arc<UdpSocket>) -> Option<FlowId> {
        let mut table = self.lock();
        if let Some(flow) = table.by_src.get(&(port, client)).copied() {
            if let Some(entry) = table.by_flow.get(&flow) {
                entry.activity.touch();
            }
            return Some(flow);
        }
        if table.by_flow.len() >= MAX_UDP_FLOWS_PER_PEER {
            return None;
        }
        let flow = FlowId(self.next.fetch_add(1, Ordering::Relaxed));
        let activity = Activity::new();
        activity.touch();
        table.by_src.insert((port, client), flow);
        table.by_flow.insert(
            flow,
            FriendFlow {
                socket: socket.clone(),
                client,
                port,
                activity,
            },
        );
        Some(flow)
    }

    fn lookup(&self, header: DatagramHeader) -> Option<(Arc<UdpSocket>, SocketAddr)> {
        let table = self.lock();
        let flow = table.by_flow.get(&header.flow)?;
        if flow.port != header.port {
            return None;
        }
        flow.activity.touch();
        Some((flow.socket.clone(), flow.client))
    }

    fn sweep(&self, idle: Duration) {
        self.lock().retain(|flow| flow.activity.idle_for() < idle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn udp_limit_preserves_existing_clients_and_listener_drop_releases_slots() {
        let socket = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let flows = FriendFlows::default();
        let guard = ListenerFlows {
            flows: &flows,
            socket: &socket,
        };
        let register =
            |port| flows.flow_for(7777, SocketAddr::from(([127, 0, 0, 1], port)), &socket);
        let first = register(1).unwrap();
        for port in 2..=MAX_UDP_FLOWS_PER_PEER {
            assert!(register(port as u16).is_some());
        }
        assert!(register(9000).is_none());
        assert_eq!(register(1), Some(first));
        let reply = |port| flows.lookup(DatagramHeader { port, flow: first });
        assert!(reply(7777).is_some());
        assert!(reply(7778).is_none());

        drop(guard);
        assert!(reply(7777).is_none());
        assert_ne!(register(1).unwrap(), first);
    }
}
