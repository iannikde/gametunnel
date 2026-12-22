//! Datenformat auf der iroh-Verbindung.
//!
//! - Jeder bidirektionale Stream beginnt mit einem Art-Byte ([`StreamKind`]).
//!   Ein TCP-Stream trägt danach den Ziel-Port (u16, Big Endian).
//!   Ein Browser-Spiel trägt stattdessen die Einladungskennung (32 Hex-Zeichen).
//! - Jedes UDP-Datagramm trägt einen Kopf aus Ziel-Port (u16) und
//!   Spieler-Kennung ([`FlowId`], u32), danach die Nutzdaten.
//! - Zu große UDP-Pakete gehen über einen unidirektionalen Stream mit
//!   Art-Byte [`StreamKind::UdpOversize`] und demselben Kopf.

use bytes::{BufMut, Bytes, BytesMut};
use thiserror::Error;

/// Länge des Kopfes vor jedem UDP-Datagramm.
pub const DATAGRAM_HEADER_LEN: usize = 6;

/// Größtes UDP-Paket, das weitergeleitet wird (IPv4-Maximum ohne Kopf).
pub const MAX_UDP_PAYLOAD: usize = 65_507;

/// Art eines QUIC-Streams, steht im ersten Byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StreamKind {
    /// Steuerkanal: Anmeldung, Server-Liste, Lebenszeichen.
    Control = 0,
    /// Eine weitergeleitete TCP-Verbindung.
    Tcp = 1,
    /// Ein UDP-Paket, das nicht in ein Datagramm passt.
    UdpOversize = 2,
    /// HTTP für ein eingeladenes Browser-Spiel.
    Web = 3,
}

impl TryFrom<u8> for StreamKind {
    type Error = WireError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Control),
            1 => Ok(Self::Tcp),
            2 => Ok(Self::UdpOversize),
            3 => Ok(Self::Web),
            other => Err(WireError::UnknownStreamKind(other)),
        }
    }
}

/// Kennung eines UDP-Absenders beim Freund (ein Spieler bzw. ein Socket im Spiel).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FlowId(pub u32);

/// Kopf eines weitergeleiteten UDP-Pakets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatagramHeader {
    pub port: u16,
    pub flow: FlowId,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WireError {
    #[error("Datagramm zu kurz: {0} Bytes")]
    TooShort(usize),
    #[error("unbekannte Stream-Art {0}")]
    UnknownStreamKind(u8),
}

/// Setzt Kopf und Nutzdaten zu einem Datagramm zusammen.
pub fn encode_datagram(header: DatagramHeader, payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(DATAGRAM_HEADER_LEN + payload.len());
    buf.put_u16(header.port);
    buf.put_u32(header.flow.0);
    buf.put_slice(payload);
    buf.freeze()
}

/// Trennt ein Datagramm in Kopf und Nutzdaten, ohne zu kopieren.
pub fn decode_datagram(datagram: &Bytes) -> Result<(DatagramHeader, Bytes), WireError> {
    if datagram.len() < DATAGRAM_HEADER_LEN {
        return Err(WireError::TooShort(datagram.len()));
    }
    let port = u16::from_be_bytes([datagram[0], datagram[1]]);
    let flow = u32::from_be_bytes([datagram[2], datagram[3], datagram[4], datagram[5]]);
    let header = DatagramHeader {
        port,
        flow: FlowId(flow),
    };
    Ok((header, datagram.slice(DATAGRAM_HEADER_LEN..)))
}

/// Kopf eines TCP-Streams: Art-Byte und Ziel-Port.
pub fn tcp_stream_header(port: u16) -> [u8; 3] {
    let [hi, lo] = port.to_be_bytes();
    [StreamKind::Tcp as u8, hi, lo]
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn rejects_datagram_shorter_than_header() {
        let short = Bytes::from_static(&[0, 1, 2]);
        assert_eq!(decode_datagram(&short), Err(WireError::TooShort(3)));
    }

    #[test]
    fn decodes_empty_payload() {
        let header = DatagramHeader {
            port: 7777,
            flow: FlowId(9),
        };
        let encoded = encode_datagram(header, &[]);
        let (decoded, payload) = decode_datagram(&encoded).unwrap();
        assert_eq!(decoded, header);
        assert!(payload.is_empty());
    }

    #[test]
    fn tcp_header_carries_kind_and_port() {
        assert_eq!(tcp_stream_header(25565), [1, 0x63, 0xDD]);
    }

    #[test]
    fn stream_kind_roundtrip_and_unknown() {
        for kind in [
            StreamKind::Control,
            StreamKind::Tcp,
            StreamKind::UdpOversize,
            StreamKind::Web,
        ] {
            assert_eq!(StreamKind::try_from(kind as u8), Ok(kind));
        }
        assert_eq!(
            StreamKind::try_from(7),
            Err(WireError::UnknownStreamKind(7))
        );
    }

    proptest! {
        #[test]
        fn datagram_roundtrip(port in any::<u16>(), flow in any::<u32>(), payload in prop::collection::vec(any::<u8>(), 0..1500)) {
            let header = DatagramHeader { port, flow: FlowId(flow) };
            let encoded = encode_datagram(header, &payload);
            prop_assert_eq!(encoded.len(), DATAGRAM_HEADER_LEN + payload.len());
            let (decoded, rest) = decode_datagram(&encoded).unwrap();
            prop_assert_eq!(decoded, header);
            prop_assert_eq!(&rest[..], &payload[..]);
        }
    }
}
