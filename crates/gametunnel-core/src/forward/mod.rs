//! Weiterleitung von TCP und UDP über eine iroh-Verbindung.
//!
//! - [`host`]: nimmt Streams und Datagramme an und spricht mit dem Spielserver.
//! - [`friend`]: lauscht auf 127.0.0.N und schickt alles zum Host.

pub mod friend;
pub mod host;

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendDatagramError, SendStream, VarInt};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tracing::debug;

use crate::wire::{DATAGRAM_HEADER_LEN, DatagramHeader, StreamKind, encode_datagram};

/// Standard-Leerlaufzeit, nach der eine UDP-Zuordnung verfällt.
pub const DEFAULT_UDP_IDLE: Duration = Duration::from_secs(120);

/// Maximale Zahl gleichzeitiger UDP-Zuordnungen je Gegenstelle.
const MAX_UDP_FLOWS_PER_PEER: usize = 64;
const UDP_STREAM_TIMEOUT: Duration = Duration::from_secs(10);

/// Fehlercode für abgebrochene Streams.
const STREAM_ABORTED: VarInt = VarInt::from_u32(1);

/// Verbindet eine TCP-Verbindung mit einem QUIC-Stream in beide Richtungen.
///
/// Ein sauberes Ende (EOF) wird als Halbschluss weitergegeben. Bricht eine
/// Richtung mit Fehler ab, werden beide Seiten abgebrochen.
pub(crate) async fn splice_tcp(
    tcp: TcpStream,
    send: &mut SendStream,
    recv: &mut RecvStream,
) -> io::Result<()> {
    let _ = tcp.set_nodelay(true);
    let (mut tcp_read, mut tcp_write) = tcp.into_split();
    let result = {
        let upstream = async {
            tokio::io::copy(&mut tcp_read, send).await?;
            send.finish().map_err(io::Error::other)
        };
        let downstream = async {
            tokio::io::copy(recv, &mut tcp_write).await?;
            tcp_write.shutdown().await
        };
        tokio::pin!(upstream, downstream);
        let (mut up_done, mut down_done) = (false, false);
        loop {
            tokio::select! {
                r = &mut upstream, if !up_done => {
                    up_done = true;
                    if let Err(e) = r { break Err(e); }
                }
                r = &mut downstream, if !down_done => {
                    down_done = true;
                    if let Err(e) = r { break Err(e); }
                }
            }
            if up_done && down_done {
                break Ok(());
            }
        }
    };
    if result.is_err() {
        let _ = send.reset(STREAM_ABORTED);
        let _ = recv.stop(STREAM_ABORTED);
    }
    result
}

/// Schickt ein UDP-Paket zur Gegenseite: als Datagramm, wenn es passt,
/// sonst über einen eigenen unidirektionalen Stream.
pub(crate) async fn send_udp(conn: &Connection, header: DatagramHeader, payload: &[u8]) {
    let fits = conn
        .max_datagram_size()
        .is_some_and(|max| DATAGRAM_HEADER_LEN + payload.len() <= max);
    if fits {
        match conn.send_datagram(encode_datagram(header, payload)) {
            Ok(()) => return,
            Err(SendDatagramError::TooLarge) => {}
            Err(e) => {
                debug!("UDP-Paket verworfen: {e}");
                return;
            }
        }
    }
    match tokio::time::timeout(UDP_STREAM_TIMEOUT, send_oversize(conn, header, payload)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => debug!("großes UDP-Paket verworfen: {e}"),
        Err(_) => debug!("Zeitüberschreitung beim Senden eines großen UDP-Pakets"),
    }
}

/// Beim Abbruch würde das automatische Stream-Ende ein halbes UDP-Paket
/// als vollständiges Paket ausliefern. Ein Reset verwirft auch den Anfang.
struct PendingDatagram {
    stream: SendStream,
    complete: bool,
}

impl Drop for PendingDatagram {
    fn drop(&mut self) {
        if !self.complete {
            let _ = self.stream.reset(STREAM_ABORTED);
        }
    }
}

async fn send_oversize(
    conn: &Connection,
    header: DatagramHeader,
    payload: &[u8],
) -> io::Result<()> {
    let mut packet = PendingDatagram {
        stream: conn.open_uni().await.map_err(io::Error::other)?,
        complete: false,
    };
    let stream = &mut packet.stream;
    stream
        .write_all(&[StreamKind::UdpOversize as u8])
        .await
        .map_err(io::Error::other)?;
    stream
        .write_all(&encode_datagram(header, payload))
        .await
        .map_err(io::Error::other)?;
    stream.finish().map_err(io::Error::other)?;
    packet.complete = true;
    Ok(())
}

/// Ein unvollständiges Paket darf seinen Stream und die beim Annehmen
/// gültige Freigabeliste nicht dauerhaft belegen.
pub(crate) async fn read_oversize(recv: RecvStream) -> io::Result<bytes::Bytes> {
    tokio::time::timeout(UDP_STREAM_TIMEOUT, read_udp_stream(recv)).await?
}

async fn read_udp_stream(mut recv: RecvStream) -> io::Result<bytes::Bytes> {
    let mut kind = [0u8; 1];
    recv.read_exact(&mut kind).await.map_err(io::Error::other)?;
    if StreamKind::try_from(kind[0]) != Ok(StreamKind::UdpOversize) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unerwartete Stream-Art",
        ));
    }
    let data = recv
        .read_to_end(DATAGRAM_HEADER_LEN + crate::wire::MAX_UDP_PAYLOAD)
        .await
        .map_err(io::Error::other)?;
    Ok(bytes::Bytes::from(data))
}

/// UDP-Fehler, nach denen ein Socket weiterlaufen soll. Windows meldet ein
/// ICMP „Port unreachable“ beim nächsten `recv` als `ConnectionReset`.
pub(crate) fn is_transient_udp_error(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionRefused
    )
}

/// Zeitpunkt der letzten Aktivität, ohne Sperre lesbar.
#[derive(Debug)]
pub(crate) struct Activity {
    base: Instant,
    last_ms: AtomicU64,
}

impl Activity {
    pub(crate) fn new() -> Self {
        Self {
            base: Instant::now(),
            last_ms: AtomicU64::new(0),
        }
    }

    pub(crate) fn touch(&self) {
        let ms = self.base.elapsed().as_millis() as u64;
        self.last_ms.store(ms, Ordering::Relaxed);
    }

    pub(crate) fn idle_for(&self) -> Duration {
        let now = self.base.elapsed().as_millis() as u64;
        Duration::from_millis(now.saturating_sub(self.last_ms.load(Ordering::Relaxed)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_udp_errors() {
        assert!(is_transient_udp_error(&io::Error::from(
            io::ErrorKind::ConnectionReset
        )));
        assert!(!is_transient_udp_error(&io::Error::from(
            io::ErrorKind::AddrInUse
        )));
    }

    #[test]
    fn activity_tracks_idle_time() {
        let activity = Activity::new();
        activity.touch();
        assert!(activity.idle_for() < Duration::from_millis(50));
    }
}
