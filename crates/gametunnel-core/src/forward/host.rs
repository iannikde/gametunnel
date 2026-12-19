//! Host-Seite: Streams und Datagramme vom Freund zum Spielserver.

use std::collections::{BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use super::{
    Activity, DEFAULT_UDP_IDLE, is_transient_udp_error, read_oversize, send_udp, splice_tcp,
};
use crate::profile::PortSpec;
use crate::wire::{DatagramHeader, FlowId, MAX_UDP_PAYLOAD, StreamKind, decode_datagram};

/// Fehlercode, wenn ein Port nicht freigegeben ist.
const PORT_NOT_ALLOWED: VarInt = VarInt::from_u32(2);
/// Fehlercode, wenn der Spielserver nicht erreichbar ist.
const TARGET_UNREACHABLE: VarInt = VarInt::from_u32(3);

const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);

/// Leitet die Daten eines Freundes an die Spielserver weiter.
///
/// Weitergeleitet wird nur an `target_ip` und nur auf freigegebene Ports.
/// Die Freigabe kann sich zur Laufzeit ändern.
#[derive(Clone)]
pub struct HostForwarder {
    inner: Arc<Inner>,
}

struct Inner {
    target_ip: IpAddr,
    allowed: watch::Receiver<BTreeSet<PortSpec>>,
    udp_idle: Duration,
}

impl HostForwarder {
    pub fn new(target_ip: IpAddr, allowed: watch::Receiver<BTreeSet<PortSpec>>) -> Self {
        Self::with_udp_idle(target_ip, allowed, DEFAULT_UDP_IDLE)
    }

    pub fn with_udp_idle(
        target_ip: IpAddr,
        allowed: watch::Receiver<BTreeSet<PortSpec>>,
        udp_idle: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                target_ip,
                allowed,
                udp_idle,
            }),
        }
    }

    /// Bedient eine Verbindung, bis sie endet. Gibt den Grund des Endes zurück.
    pub async fn serve(&self, conn: Connection) -> ConnectionError {
        let cancel = CancellationToken::new();
        let _guard = cancel.clone().drop_guard();
        let flows = Arc::new(HostFlows::default());
        tokio::select! {
            e = self.accept_streams(&conn, &cancel) => e,
            e = self.accept_oversize(&conn, &flows, &cancel) => e,
            e = self.receive_datagrams(&conn, &flows, &cancel) => e,
        }
    }

    fn is_allowed(&self, spec: PortSpec) -> bool {
        self.inner.allowed.borrow().contains(&spec)
    }

    async fn accept_streams(
        &self,
        conn: &Connection,
        cancel: &CancellationToken,
    ) -> ConnectionError {
        loop {
            let (send, recv) = match conn.accept_bi().await {
                Ok(pair) => pair,
                Err(e) => return e,
            };
            let this = self.clone();
            let cancel = cancel.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = cancel.cancelled() => {}
                    _ = this.handle_stream(send, recv) => {}
                }
            });
        }
    }

    async fn handle_stream(&self, mut send: SendStream, mut recv: RecvStream) {
        let header = tokio::time::timeout(HEADER_TIMEOUT, read_tcp_header(&mut recv)).await;
        let port = match header {
            Ok(Ok(port)) => port,
            Ok(Err(e)) => {
                debug!("ungültiger Stream: {e}");
                let _ = send.reset(PORT_NOT_ALLOWED);
                return;
            }
            Err(_) => {
                debug!("Stream ohne Kopf");
                let _ = send.reset(PORT_NOT_ALLOWED);
                return;
            }
        };
        if !self.is_allowed(PortSpec::tcp(port)) {
            warn!("TCP-Port {port} ist nicht freigegeben, Stream abgewiesen");
            let _ = send.reset(PORT_NOT_ALLOWED);
            let _ = recv.stop(PORT_NOT_ALLOWED);
            return;
        }
        let target = SocketAddr::new(self.inner.target_ip, port);
        let tcp = match tokio::time::timeout(TCP_CONNECT_TIMEOUT, TcpStream::connect(target)).await
        {
            Ok(Ok(tcp)) => tcp,
            Ok(Err(e)) => {
                info!("Spielserver {target} nicht erreichbar: {e}");
                let _ = send.reset(TARGET_UNREACHABLE);
                let _ = recv.stop(TARGET_UNREACHABLE);
                return;
            }
            Err(_) => {
                info!("Spielserver {target} antwortet nicht");
                let _ = send.reset(TARGET_UNREACHABLE);
                let _ = recv.stop(TARGET_UNREACHABLE);
                return;
            }
        };
        debug!("TCP {target} verbunden");
        if let Err(e) = splice_tcp(tcp, send, recv).await {
            debug!("TCP {target} beendet: {e}");
        }
    }

    async fn accept_oversize(
        &self,
        conn: &Connection,
        flows: &Arc<HostFlows>,
        cancel: &CancellationToken,
    ) -> ConnectionError {
        loop {
            let recv = match conn.accept_uni().await {
                Ok(recv) => recv,
                Err(e) => return e,
            };
            let (this, conn, flows, cancel) =
                (self.clone(), conn.clone(), flows.clone(), cancel.clone());
            tokio::spawn(async move {
                match read_oversize(recv).await {
                    Ok(data) => this.handle_udp(&conn, &flows, &cancel, &data).await,
                    Err(e) => debug!("großes UDP-Paket unlesbar: {e}"),
                }
            });
        }
    }

    async fn receive_datagrams(
        &self,
        conn: &Connection,
        flows: &Arc<HostFlows>,
        cancel: &CancellationToken,
    ) -> ConnectionError {
        loop {
            match conn.read_datagram().await {
                Ok(datagram) => self.handle_udp(conn, flows, cancel, &datagram).await,
                Err(e) => return e,
            }
        }
    }

    async fn handle_udp(
        &self,
        conn: &Connection,
        flows: &Arc<HostFlows>,
        cancel: &CancellationToken,
        datagram: &Bytes,
    ) {
        let (header, payload) = match decode_datagram(datagram) {
            Ok(parts) => parts,
            Err(e) => {
                debug!("ungültiges Datagramm: {e}");
                return;
            }
        };
        if !self.is_allowed(PortSpec::udp(header.port)) {
            debug!(
                "UDP-Port {} ist nicht freigegeben, Paket verworfen",
                header.port
            );
            return;
        }
        let flow = match flows.get(header) {
            Some(flow) => flow,
            None => match self.open_flow(conn, flows, cancel, header).await {
                Ok(flow) => flow,
                Err(e) => {
                    warn!("UDP-Socket für Port {} nicht möglich: {e}", header.port);
                    return;
                }
            },
        };
        flow.activity.touch();
        if let Err(e) = flow.socket.send(&payload).await
            && !is_transient_udp_error(&e)
        {
            debug!("UDP an Spielserver fehlgeschlagen: {e}");
        }
    }

    /// Legt für einen Spieler einen eigenen UDP-Socket zum Spielserver an.
    async fn open_flow(
        &self,
        conn: &Connection,
        flows: &Arc<HostFlows>,
        cancel: &CancellationToken,
        header: DatagramHeader,
    ) -> std::io::Result<Arc<HostFlow>> {
        let target = SocketAddr::new(self.inner.target_ip, header.port);
        let socket = UdpSocket::bind(unspecified_for(target.ip())).await?;
        socket.connect(target).await?;
        let flow = Arc::new(HostFlow {
            socket: Arc::new(socket),
            activity: Activity::new(),
        });
        flow.activity.touch();
        let stored = flows.insert(header, flow.clone());
        if Arc::ptr_eq(&stored, &flow) {
            debug!("UDP-Zuordnung {} → {target}", header.flow.0);
            tokio::spawn(flow_reader(
                conn.clone(),
                flows.clone(),
                flow,
                header,
                self.inner.udp_idle,
                cancel.clone(),
            ));
        }
        Ok(stored)
    }
}

/// Liest Antworten des Spielservers und schickt sie zum Freund zurück.
async fn flow_reader(
    conn: Connection,
    flows: Arc<HostFlows>,
    flow: Arc<HostFlow>,
    header: DatagramHeader,
    idle: Duration,
    cancel: CancellationToken,
) {
    let mut buf = vec![0u8; MAX_UDP_PAYLOAD];
    let check = idle.min(Duration::from_secs(10));
    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            r = tokio::time::timeout(check, flow.socket.recv(&mut buf)) => match r {
                Ok(Ok(n)) => {
                    flow.activity.touch();
                    send_udp(&conn, header, &buf[..n]).await;
                }
                Ok(Err(e)) if is_transient_udp_error(&e) => continue,
                Ok(Err(e)) => {
                    debug!("UDP vom Spielserver: {e}");
                    break;
                }
                Err(_) => {
                    if flow.activity.idle_for() >= idle {
                        debug!("UDP-Zuordnung {} verfällt", header.flow.0);
                        break;
                    }
                }
            }
        }
    }
    flows.remove(header);
}

fn unspecified_for(ip: IpAddr) -> SocketAddr {
    match ip {
        IpAddr::V4(_) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
        IpAddr::V6(_) => SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0),
    }
}

async fn read_tcp_header(recv: &mut RecvStream) -> std::io::Result<u16> {
    let mut kind = [0u8; 1];
    recv.read_exact(&mut kind)
        .await
        .map_err(std::io::Error::other)?;
    match StreamKind::try_from(kind[0]) {
        Ok(StreamKind::Tcp) => {}
        Ok(other) => {
            return Err(std::io::Error::other(format!(
                "Stream-Art {other:?} hier nicht erlaubt"
            )));
        }
        Err(e) => return Err(std::io::Error::other(e)),
    }
    let mut port = [0u8; 2];
    recv.read_exact(&mut port)
        .await
        .map_err(std::io::Error::other)?;
    Ok(u16::from_be_bytes(port))
}

struct HostFlow {
    socket: Arc<UdpSocket>,
    activity: Activity,
}

/// UDP-Zuordnungen einer Verbindung: (Port, Spieler) → Socket zum Spielserver.
#[derive(Default)]
struct HostFlows {
    map: Mutex<HashMap<(u16, FlowId), Arc<HostFlow>>>,
}

impl HostFlows {
    fn get(&self, header: DatagramHeader) -> Option<Arc<HostFlow>> {
        self.lock().get(&(header.port, header.flow)).cloned()
    }

    /// Fügt eine Zuordnung ein. Hat ein anderer Task schneller eine angelegt,
    /// gewinnt die vorhandene.
    fn insert(&self, header: DatagramHeader, flow: Arc<HostFlow>) -> Arc<HostFlow> {
        self.lock()
            .entry((header.port, header.flow))
            .or_insert(flow)
            .clone()
    }

    fn remove(&self, header: DatagramHeader) {
        self.lock().remove(&(header.port, header.flow));
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(u16, FlowId), Arc<HostFlow>>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}
