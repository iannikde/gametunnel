//! Host-Seite: Streams und Datagramme vom Freund zum Spielserver.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use super::{
    Activity, DEFAULT_UDP_IDLE, MAX_UDP_FLOWS_PER_PEER, is_transient_udp_error, read_oversize,
    send_udp, splice_tcp,
};
use crate::profile::PortSpec;
use crate::web::{ID_LEN, WebGrant};
use crate::wire::{DatagramHeader, FlowId, MAX_UDP_PAYLOAD, StreamKind, decode_datagram};

/// Fehlercode, wenn ein Port nicht freigegeben ist.
const PORT_NOT_ALLOWED: VarInt = VarInt::from_u32(2);
/// Fehlercode, wenn der Spielserver nicht erreichbar ist.
const TARGET_UNREACHABLE: VarInt = VarInt::from_u32(3);

const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HOST_UDP_FLOWS: usize = 256;
const MAX_HOST_WEB_STREAMS: usize = 128;
const MAX_PEER_WEB_STREAMS: usize = 32;

type Grants = BTreeMap<PortSpec, CancellationToken>;

/// Freigaben und UDP-Kontingent für alle Verbindungen eines Hosts.
#[derive(Clone)]
pub struct PortGrants {
    ports: Arc<Mutex<Arc<Grants>>>,
    udp_slots: Arc<Semaphore>,
    web_slots: Arc<Semaphore>,
}

impl Default for PortGrants {
    fn default() -> Self {
        Self {
            ports: Default::default(),
            udp_slots: Arc::new(Semaphore::new(MAX_HOST_UDP_FLOWS)),
            web_slots: Arc::new(Semaphore::new(MAX_HOST_WEB_STREAMS)),
        }
    }
}

impl PortGrants {
    /// Jeder Entzug bricht die zugehörigen Weiterleitungen ab, auch wenn
    /// derselbe Port unmittelbar danach wieder freigegeben wird.
    pub fn replace(&self, ports: BTreeSet<PortSpec>) {
        let mut current = self.ports.lock().unwrap_or_else(|e| e.into_inner());
        if current.keys().eq(ports.iter()) {
            return;
        }
        let grants = Arc::make_mut(&mut current);
        grants.retain(|spec, token| {
            if ports.contains(spec) {
                return true;
            }
            token.cancel();
            false
        });
        for port in ports {
            grants.entry(port).or_default();
        }
    }

    // Ein Stream gehört zu den Freigaben beim Annehmen, auch wenn sein
    // Kopf erst nach einem Wechsel der Freigaben eintrifft.
    fn snapshot(&self) -> Arc<Grants> {
        self.ports.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Leitet die Daten eines Freundes an die Spielserver weiter.
///
/// TCP und UDP gehen nur an `target_ip` und nur auf freigegebene Ports.
/// Für HTTP gelten eigene, an genau diese Sitzung gebundene Einladungen.
#[derive(Clone)]
pub struct HostForwarder {
    inner: Arc<Inner>,
    web: Option<watch::Receiver<Vec<WebGrant>>>,
}

struct Inner {
    target_ip: IpAddr,
    allowed: PortGrants,
    udp_idle: Duration,
    web_slots: Semaphore,
}

impl HostForwarder {
    pub fn new(target_ip: IpAddr, allowed: PortGrants) -> Self {
        Self::with_udp_idle(target_ip, allowed, DEFAULT_UDP_IDLE)
    }

    pub fn with_udp_idle(target_ip: IpAddr, allowed: PortGrants, udp_idle: Duration) -> Self {
        Self {
            inner: Arc::new(Inner {
                target_ip,
                allowed,
                udp_idle,
                web_slots: Semaphore::new(MAX_PEER_WEB_STREAMS),
            }),
            web: None,
        }
    }

    pub(crate) fn with_web(mut self, web: watch::Receiver<Vec<WebGrant>>) -> Self {
        self.web = Some(web);
        self
    }

    /// Bedient eine Verbindung, bis sie endet. Gibt den Grund des Endes zurück.
    pub async fn serve(&self, conn: Connection) -> ConnectionError {
        self.serve_until(conn, CancellationToken::new()).await
    }

    /// Beendet alle Weiterleitungen auch bei Abbruch der Sitzung.
    pub async fn serve_until(
        &self,
        conn: Connection,
        session: CancellationToken,
    ) -> ConnectionError {
        let cancel = session.child_token();
        let _guard = cancel.clone().drop_guard();
        let flows = Arc::new(HostFlows::new(
            self.inner.allowed.udp_slots.clone(),
            cancel.clone(),
        ));
        tokio::select! {
            biased;
            _ = cancel.cancelled() => ConnectionError::LocallyClosed,
            e = self.accept_streams(&conn, &cancel) => e,
            e = self.accept_oversize(&conn, &flows) => e,
            e = self.receive_datagrams(&conn, &flows) => e,
        }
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
            let grants = self.inner.allowed.snapshot();
            tokio::spawn(async move {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {}
                    _ = this.handle_stream(send, recv, grants) => {}
                }
            });
        }
    }

    async fn handle_stream(&self, mut send: SendStream, mut recv: RecvStream, grants: Arc<Grants>) {
        let header = tokio::time::timeout(HEADER_TIMEOUT, read_stream_header(&mut recv)).await;
        let port = match header {
            Ok(Ok(StreamHeader::Tcp(port))) => port,
            Ok(Ok(StreamHeader::Web(id))) => {
                drop(grants);
                return self.forward_web(&id, send, recv).await;
            }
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
        let Some(revoked) = grants.get(&PortSpec::tcp(port)).cloned() else {
            warn!("TCP-Port {port} ist nicht freigegeben, Stream abgewiesen");
            let _ = send.reset(PORT_NOT_ALLOWED);
            let _ = recv.stop(PORT_NOT_ALLOWED);
            return;
        };
        drop(grants);
        tokio::select! {
            biased;
            _ = revoked.cancelled() => {
                let _ = send.reset(PORT_NOT_ALLOWED);
                let _ = recv.stop(PORT_NOT_ALLOWED);
            }
            _ = self.forward_tcp(port, &mut send, &mut recv) => {}
        }
    }

    async fn forward_web(&self, id: &[u8; ID_LEN], mut send: SendStream, mut recv: RecvStream) {
        let grant = self.web.as_ref().and_then(|web| {
            web.borrow()
                .iter()
                .find(|g| g.invite.id.as_bytes() == id && !g.cancel.is_cancelled())
                .map(|g| (g.target.clone(), g.cancel.child_token()))
        });
        let (Some((target, cancel)), Ok(_local), Ok(_global)) = (
            grant,
            self.inner.web_slots.try_acquire(),
            self.inner.allowed.web_slots.try_acquire(),
        ) else {
            let _ = send.reset(PORT_NOT_ALLOWED);
            let _ = recv.stop(PORT_NOT_ALLOWED);
            return;
        };
        let _guard = cancel.clone().drop_guard();
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {}
            _ = crate::browser_proxy::serve_host(target, send, recv, cancel.clone()) => {}
        }
    }

    async fn forward_tcp(&self, port: u16, send: &mut SendStream, recv: &mut RecvStream) {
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

    async fn accept_oversize(&self, conn: &Connection, flows: &Arc<HostFlows>) -> ConnectionError {
        loop {
            let recv = match conn.accept_uni().await {
                Ok(recv) => recv,
                Err(e) => return e,
            };
            let (this, conn, flows) = (self.clone(), conn.clone(), flows.clone());
            let grants = self.inner.allowed.snapshot();
            tokio::spawn(async move {
                tokio::select! {
                    biased;
                    _ = flows.cancel.cancelled() => {}
                    result = read_oversize(recv) => match result {
                        Ok(data) => this.handle_udp(&conn, &flows, &grants, &data).await,
                        Err(e) => debug!("großes UDP-Paket unlesbar: {e}"),
                    }
                }
            });
        }
    }

    async fn receive_datagrams(
        &self,
        conn: &Connection,
        flows: &Arc<HostFlows>,
    ) -> ConnectionError {
        loop {
            match conn.read_datagram().await {
                Ok(datagram) => {
                    self.handle_udp(conn, flows, &self.inner.allowed.snapshot(), &datagram)
                        .await
                }
                Err(e) => return e,
            }
        }
    }

    async fn handle_udp(
        &self,
        conn: &Connection,
        flows: &Arc<HostFlows>,
        grants: &Grants,
        datagram: &Bytes,
    ) {
        let (header, payload) = match decode_datagram(datagram) {
            Ok(parts) => parts,
            Err(e) => {
                debug!("ungültiges Datagramm: {e}");
                return;
            }
        };
        let Some(revoked) = grants.get(&PortSpec::udp(header.port)) else {
            debug!(
                "UDP-Port {} ist nicht freigegeben, Paket verworfen",
                header.port
            );
            return;
        };
        tokio::select! {
            biased;
            _ = flows.cancel.cancelled() => {}
            _ = revoked.cancelled() => {}
            _ = self.forward_udp(conn, flows, revoked, header, &payload) => {}
        }
    }

    async fn forward_udp(
        &self,
        conn: &Connection,
        flows: &Arc<HostFlows>,
        revoked: &CancellationToken,
        header: DatagramHeader,
        payload: &[u8],
    ) {
        let flow = match flows.get(header) {
            Some(flow) => flow,
            None => match self.open_flow(conn, flows, revoked, header).await {
                Ok(Some(flow)) => flow,
                Ok(None) => return,
                Err(e) => {
                    warn!("UDP-Socket für Port {} nicht möglich: {e}", header.port);
                    return;
                }
            },
        };
        if revoked.is_cancelled() || flows.cancel.is_cancelled() {
            return;
        }
        flow.activity.touch();
        if let Err(e) = flow.socket.send(payload).await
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
        revoked: &CancellationToken,
        header: DatagramHeader,
    ) -> std::io::Result<Option<Arc<HostFlow>>> {
        let Some(permits) = flows.reserve() else {
            return Ok(None);
        };
        let target = SocketAddr::new(self.inner.target_ip, header.port);
        let socket = UdpSocket::bind(unspecified_for(target.ip())).await?;
        socket.connect(target).await?;
        let flow = Arc::new(HostFlow {
            socket,
            activity: Activity::new(),
            revoked: revoked.clone(),
            _permits: permits,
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
            ));
        }
        Ok(Some(stored))
    }
}

/// Liest Antworten des Spielservers und schickt sie zum Freund zurück.
async fn flow_reader(
    conn: Connection,
    flows: Arc<HostFlows>,
    flow: Arc<HostFlow>,
    header: DatagramHeader,
    idle: Duration,
) {
    let mut buf = vec![0u8; MAX_UDP_PAYLOAD];
    let check = idle.min(Duration::from_secs(10));
    loop {
        tokio::select! {
            biased;
            _ = flows.cancel.cancelled() => break,
            _ = flow.revoked.cancelled() => break,
            r = tokio::time::timeout(check, flow.socket.recv(&mut buf)) => match r {
                Ok(Ok(n)) => {
                    flow.activity.touch();
                    tokio::select! {
                        biased;
                        _ = flows.cancel.cancelled() => break,
                        _ = flow.revoked.cancelled() => break,
                        _ = send_udp(&conn, header, &buf[..n]) => {}
                    }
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
    flows.remove(header, &flow);
}

fn unspecified_for(ip: IpAddr) -> SocketAddr {
    match ip {
        IpAddr::V4(_) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
        IpAddr::V6(_) => SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0),
    }
}

enum StreamHeader {
    Tcp(u16),
    Web([u8; ID_LEN]),
}

async fn read_stream_header(recv: &mut RecvStream) -> std::io::Result<StreamHeader> {
    let mut kind = [0u8; 1];
    recv.read_exact(&mut kind)
        .await
        .map_err(std::io::Error::other)?;
    match StreamKind::try_from(kind[0]) {
        Ok(StreamKind::Tcp) => {
            let mut port = [0u8; 2];
            recv.read_exact(&mut port)
                .await
                .map_err(std::io::Error::other)?;
            Ok(StreamHeader::Tcp(u16::from_be_bytes(port)))
        }
        Ok(StreamKind::Web) => {
            let mut id = [0u8; ID_LEN];
            recv.read_exact(&mut id)
                .await
                .map_err(std::io::Error::other)?;
            Ok(StreamHeader::Web(id))
        }
        Ok(other) => Err(std::io::Error::other(format!(
            "Stream-Art {other:?} hier nicht erlaubt"
        ))),
        Err(e) => Err(std::io::Error::other(e)),
    }
}

struct HostFlow {
    socket: UdpSocket,
    activity: Activity,
    revoked: CancellationToken,
    _permits: (OwnedSemaphorePermit, OwnedSemaphorePermit),
}

/// UDP-Zuordnungen einer Verbindung: (Port, Spieler) → Socket zum Spielserver.
struct HostFlows {
    map: Mutex<HashMap<(u16, FlowId), Arc<HostFlow>>>,
    local: Arc<Semaphore>,
    global: Arc<Semaphore>,
    cancel: CancellationToken,
}

impl HostFlows {
    fn new(global: Arc<Semaphore>, cancel: CancellationToken) -> Self {
        Self {
            map: Mutex::default(),
            local: Arc::new(Semaphore::new(MAX_UDP_FLOWS_PER_PEER)),
            global,
            cancel,
        }
    }

    // Vor dem Binden reservieren, damit parallele Streams das Limit einhalten.
    fn reserve(&self) -> Option<(OwnedSemaphorePermit, OwnedSemaphorePermit)> {
        Some((
            self.local.clone().try_acquire_owned().ok()?,
            self.global.clone().try_acquire_owned().ok()?,
        ))
    }

    fn get(&self, header: DatagramHeader) -> Option<Arc<HostFlow>> {
        self.lock()
            .get(&(header.port, header.flow))
            .filter(|f| !f.revoked.is_cancelled())
            .cloned()
    }

    /// Fügt eine Zuordnung ein. Hat ein anderer Task schneller eine angelegt,
    /// gewinnt die vorhandene.
    fn insert(&self, header: DatagramHeader, flow: Arc<HostFlow>) -> Arc<HostFlow> {
        let mut map = self.lock();
        let entry = map
            .entry((header.port, header.flow))
            .or_insert_with(|| flow.clone());
        if entry.revoked.is_cancelled() {
            *entry = flow;
        }
        entry.clone()
    }

    fn remove(&self, header: DatagramHeader, flow: &Arc<HostFlow>) {
        let key = (header.port, header.flow);
        let mut map = self.lock();
        if map.get(&key).is_some_and(|f| Arc::ptr_eq(f, flow)) {
            map.remove(&key);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(u16, FlowId), Arc<HostFlow>>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revocation_only_cancels_the_matching_protocol_and_generation() {
        let grants = PortGrants::default();
        let tcp = PortSpec::tcp(7777);
        let udp = PortSpec::udp(7777);
        grants.replace([tcp, udp].into());
        let old = grants.snapshot();
        grants.replace([tcp].into());
        grants.replace([tcp, udp].into());

        assert!(old[&udp].is_cancelled());
        assert!(!old[&tcp].is_cancelled());
        assert!(!grants.snapshot()[&udp].is_cancelled());
    }

    #[test]
    fn udp_reservations_are_bounded_per_connection_and_per_host() {
        let grants = PortGrants::default();
        let connection = || HostFlows::new(grants.udp_slots.clone(), CancellationToken::new());
        let first = connection();
        let second = connection();
        let mut occupied: Vec<_> = (0..MAX_UDP_FLOWS_PER_PEER)
            .map(|_| first.reserve().unwrap())
            .collect();
        assert!(first.reserve().is_none());
        assert!(second.reserve().is_some());

        let remaining = MAX_HOST_UDP_FLOWS - MAX_UDP_FLOWS_PER_PEER;
        let _other_sessions = grants.udp_slots.try_acquire_many(remaining as u32).unwrap();
        assert!(second.reserve().is_none());
        occupied.pop();
        assert!(second.reserve().is_some());
    }
}
