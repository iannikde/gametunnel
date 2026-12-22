//! Der bestehende Tunnel darf bei einem Wegwechsel über Relays weiterlaufen.
//! Chattexte gehen deshalb ausschließlich über eigene, kurzlebige QUIC-Endpoints
//! ohne Relay und ohne Adresssuche. Die angemeldete Verbindung authentifiziert
//! beide temporären IDs und liefert die IP. Der Partner nennt nur den UDP-Port.

use std::net::SocketAddr;
use std::time::Duration;

use iroh::endpoint::{
    Connection, PortmapperConfig, QuicTransportConfig, RecvStream, SendStream, VarInt, presets,
};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr};
use tokio::sync::{Notify, mpsc};
use tokio::time::timeout;

use super::{Active, ChatError, Edit, MAX_CHARS, Outgoing, clean};

const CHAT_ALPN: &[u8] = b"gametunnel/chat/1";
const CONNECT: Duration = Duration::from_secs(5);
const DELIVERY: Duration = Duration::from_secs(5);
const MAX_TEXT: usize = 4 * MAX_CHARS;
const IDLE: Duration = Duration::from_secs(120);

pub(super) fn direct_addr(conn: &Connection) -> Option<SocketAddr> {
    conn.paths()
        .iter()
        .find(|p| p.is_selected())
        .and_then(|path| match path.remote_addr() {
            TransportAddr::Ip(ip) => Some(*ip),
            _ => None,
        })
}

async fn endpoint(host: bool) -> Option<Endpoint> {
    let config = QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(VarInt::from_u32(2))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .stream_receive_window(VarInt::from_u32(8192))
        .receive_window(VarInt::from_u32(16384))
        .datagram_receive_buffer_size(None)
        .build();
    let mut builder = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .transport_config(config);
    if host {
        builder = builder.alpns(vec![CHAT_ALPN.to_vec()]);
    }
    builder.bind().await.ok()
}

/// Einziger vom Host eröffneter bidirektionaler Stream. Alte Clients bekommen
/// ihn nie. Über ihn gehen nur Startsignal, temporäre ID und Port.
async fn rendezvous(conn: &Connection, host: bool) -> Option<(SendStream, RecvStream)> {
    if host {
        let (mut send, recv) = conn.open_bi().await.ok()?;
        send.write_all(&[1]).await.ok()?;
        Some((send, recv))
    } else {
        let (send, mut recv) = conn.accept_bi().await.ok()?;
        let mut version = [0];
        recv.read_exact(&mut version).await.ok()?;
        (version == [1]).then_some((send, recv))
    }
}

async fn dial(ep: &Endpoint, addr: EndpointAddr, host: bool) -> Option<Connection> {
    if !host {
        return ep.connect(addr, CHAT_ALPN).await.ok();
    }
    // Der gleichzeitige ausgehende Versuch auf beiden Seiten kann die
    // NAT-Zuordnung öffnen. Nur der vom Gast eröffnete Kanal wird verwendet.
    let expected = addr.id;
    let outgoing = ep.connect(addr, CHAT_ALPN);
    tokio::pin!(outgoing);
    let incoming = async {
        let conn = ep.accept().await?.await.ok()?;
        (conn.remote_id() == expected).then_some(conn)
    };
    tokio::pin!(incoming);
    tokio::select! {
        result = &mut incoming => result,
        _ = &mut outgoing => incoming.await,
    }
}

/// Ein längeres Gespräch hält die direkte Verbindung offen. In Pausen
/// werden beide Zusatz-Endpoints geschlossen und bei Bedarf neu aufgebaut.
async fn until_idle(activity: &Notify) {
    while timeout(IDLE, activity.notified()).await.is_ok() {}
}

struct Link {
    endpoint: Endpoint,
    conn: Connection,
}

impl Active<'_> {
    pub(super) async fn serve(&self, host: bool, mut rx: mpsc::Receiver<Outgoing>) -> Option<()> {
        let (mut send, mut recv) = rendezvous(self.conn, host).await?;
        loop {
            let mut start = [0];
            let first = tokio::select! {
                item = rx.recv() => Some(item?),
                signal = recv.read_exact(&mut start) => {
                    signal.ok()?;
                    None
                },
            };
            send.write_all(&[1]).await.ok()?;
            if first.is_some() {
                timeout(CONNECT, recv.read_exact(&mut start))
                    .await
                    .ok()?
                    .ok()?;
            }
            if start != [1] {
                return None;
            }
            let link = timeout(CONNECT, self.negotiate(host, &mut send, &mut recv))
                .await
                .ok()?;
            let Some(link) = link else {
                if let Some(first) = first {
                    let _ = first.reply.send(Err(ChatError::NoPath));
                }
                // Auch bei fehlerhaften Anfragen nur begrenzt neue Sockets anlegen.
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            };
            tokio::select! {
                _ = self.incoming(&link.conn) => {},
                _ = self.outgoing(&link.conn, first, &mut rx) => {},
                _ = until_idle(&self.activity) => {},
            }
            link.conn.close(0u32.into(), b"chat closed");
            link.endpoint.close().await;
        }
    }

    async fn offer(&self, host: bool, offer: &mut [u8; 34]) -> Option<(Endpoint, SocketAddr)> {
        let addr = direct_addr(self.conn)?;
        let ep = endpoint(host).await?;
        let port = ep
            .bound_sockets()
            .into_iter()
            .find(|a| a.is_ipv4() == addr.is_ipv4())?
            .port();
        offer[..32].copy_from_slice(ep.id().as_bytes());
        offer[32..].copy_from_slice(&port.to_be_bytes());
        Some((ep, addr))
    }

    async fn negotiate(
        &self,
        host: bool,
        send: &mut SendStream,
        recv: &mut RecvStream,
    ) -> Option<Link> {
        // Auch bei einem gleichzeitigen Wechsel auf Relay die Aushandlung
        // synchron beenden. Port 0 lehnt den direkten Kanal ab.
        let mut offer = [0; 34];
        let local = self.offer(host, &mut offer).await;
        send.write_all(&offer).await.ok()?;
        recv.read_exact(&mut offer).await.ok()?;
        let (ep, mut addr) = local?;
        let id = EndpointId::from_bytes(offer[..32].try_into().ok()?).ok()?;
        let port = u16::from_be_bytes([offer[32], offer[33]]);
        if port < 1024 || id == ep.id() {
            return None;
        }
        addr.set_port(port);
        let remote = EndpointAddr::new(id).with_ip_addr(addr);
        let conn = timeout(Duration::from_secs(4), dial(&ep, remote, host))
            .await
            .ok()??;
        Some(Link { endpoint: ep, conn })
    }

    /// Ein QUIC-Stream je Nachricht. Die Quittung folgt erst nach dem lokalen Speichern.
    async fn incoming(&self, link: &Connection) -> Option<()> {
        loop {
            let (mut send, mut recv) = link.accept_bi().await.ok()?;
            let bytes = timeout(DELIVERY, recv.read_to_end(MAX_TEXT))
                .await
                .ok()?
                .ok()?;
            let text = clean(std::str::from_utf8(&bytes).ok()?).ok()?;
            direct_addr(self.conn)?;
            self.activity.notify_one();
            let id = self.conn.remote_id();
            let saved = self
                .chat
                .history
                .apply(
                    id,
                    Edit::Append {
                        text: text.to_owned(),
                        mine: false,
                        session: self.cancel.clone(),
                    },
                )
                .await;
            let ack = match saved {
                Ok(_) => {
                    self.chat.notify(id, true);
                    1
                }
                Err(_) => 0,
            };
            send.write_all(&[ack]).await.ok()?;
            send.finish().ok()?;
            // Empfang begrenzen, damit Spiel und lokale Datei nicht überlastet werden.
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }

    async fn outgoing(
        &self,
        link: &Connection,
        first: Option<Outgoing>,
        rx: &mut mpsc::Receiver<Outgoing>,
    ) {
        if let Some(item) = first {
            self.deliver(link, item).await;
        }
        while let Some(item) = rx.recv().await {
            self.deliver(link, item).await;
        }
    }

    async fn deliver(&self, link: &Connection, item: Outgoing) {
        if item.reply.is_closed() {
            return;
        }
        if direct_addr(self.conn).is_none() || self.cancel.is_cancelled() {
            let _ = item.reply.send(Err(ChatError::Unavailable));
            return;
        }
        self.activity.notify_one();
        let result = timeout(DELIVERY, async {
            let (mut send, mut recv) = link.open_bi().await.ok()?;
            send.write_all(item.text.as_bytes()).await.ok()?;
            send.finish().ok()?;
            recv.read_to_end(1).await.ok()
        })
        .await;
        match result.as_ref().ok().and_then(Option::as_deref) {
            Some([1]) => {}
            // Experimental.1 kann den Empfang noch per Passwort sperren.
            Some([2]) => {
                let _ = item.reply.send(Err(ChatError::PeerLocked));
                return;
            }
            _ => {
                let _ = item.reply.send(Err(ChatError::Unconfirmed));
                return;
            }
        }
        let id = self.conn.remote_id();
        let messages = self
            .chat
            .history
            .apply(
                id,
                Edit::Append {
                    text: item.text,
                    mine: true,
                    session: self.cancel.clone(),
                },
            )
            .await
            .map_err(|_| ChatError::LocalCopy);
        self.chat.notify(id, false);
        let _ = item.reply.send(messages);
    }
}
