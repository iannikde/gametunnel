//! Statusabfrage für Satisfactory-Server (Lightweight Query API, Version 1).
//!
//! Satisfactory beantwortet auf seinem UDP-Spielport eine kleine Abfrage, die
//! für häufiges Nachfragen gedacht ist und nichts ins Server-Log schreibt. Ein
//! bloßer Verbindungsaufbau zu TCP 7777 dagegen landet dort als Warnung
//! („Failed to initialize SSL state …“), weil der Server HTTPS erwartet.
//!
//! Aufbau jeder Nachricht: Magic `0xF6D5` (u16), Nachrichtentyp (u8),
//! Protokollversion (u8), Nutzdaten, Abschlussbyte `0x01`. Alle Zahlen sind
//! Little Endian. Die Anfrage trägt als Nutzdaten nur ein Cookie (u64), das
//! der Server in seiner Antwort zurückschickt.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::net::UdpSocket;

use crate::profile::{PortSpec, Protocol};

/// Profil, dessen Server die Abfrage beantworten.
pub const SATISFACTORY_PROFILE_ID: &str = "satisfactory";

const MAGIC: u16 = 0xF6D5;
const POLL_SERVER_STATE: u8 = 0;
const SERVER_STATE_RESPONSE: u8 = 1;
const PROTOCOL_VERSION: u8 = 1;
const TERMINATOR: u8 = 0x01;
/// Kopf (4 Byte), Cookie (8 Byte), Abschluss (1 Byte).
const POLL_LEN: usize = 13;
/// Kopf, Cookie, Serverzustand und Abschluss. Was danach kommt (Changelist,
/// Flags, Name), braucht GameTunnel nicht und prüft es deshalb nicht.
const MIN_RESPONSE_LEN: usize = 14;
/// UDP kann Pakete verlieren, darum wird innerhalb der Wartezeit zweimal gefragt.
const ATTEMPTS: u32 = 2;

/// UDP-Port für die Statusabfrage, wenn das Profil sie kennt. Bei
/// Satisfactory ist das der UDP-Spielport.
pub fn query_port(profile_id: &str, ports: &[PortSpec]) -> Option<u16> {
    if profile_id != SATISFACTORY_PROFILE_ID {
        return None;
    }
    ports
        .iter()
        .find(|p| p.protocol == Protocol::Udp)
        .map(|p| p.port)
}

/// Fragt einen Satisfactory-Server nach seinem Zustand. `true`, wenn er
/// innerhalb von `timeout` antwortet.
pub async fn satisfactory_responds(addr: SocketAddr, timeout: Duration) -> bool {
    let bind: SocketAddr = match addr.ip() {
        IpAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        IpAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let Ok(socket) = UdpSocket::bind(bind).await else {
        return false;
    };
    if socket.connect(addr).await.is_err() {
        return false;
    }
    let cookie = new_cookie();
    let request = poll_request(cookie);
    let per_attempt = timeout / ATTEMPTS;
    let mut buf = [0u8; 1500];
    for _ in 0..ATTEMPTS {
        if socket.send(&request).await.is_err() {
            return false;
        }
        let deadline = tokio::time::Instant::now() + per_attempt;
        // Veraltete Antworten überspringen, bis die Zeit für diesen Versuch um ist.
        // Ein Fehler (z. B. „Port nicht erreichbar“) beendet den Versuch sofort.
        while let Ok(Ok(n)) = tokio::time::timeout_at(deadline, socket.recv(&mut buf)).await {
            if is_state_response(&buf[..n], cookie) {
                return true;
            }
        }
    }
    false
}

fn new_cookie() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}

fn poll_request(cookie: u64) -> [u8; POLL_LEN] {
    let mut msg = [0u8; POLL_LEN];
    msg[0..2].copy_from_slice(&MAGIC.to_le_bytes());
    msg[2] = POLL_SERVER_STATE;
    msg[3] = PROTOCOL_VERSION;
    msg[4..12].copy_from_slice(&cookie.to_le_bytes());
    msg[12] = TERMINATOR;
    msg
}

/// Prüft nur, was in jeder Antwort an fester Stelle steht: Magic, Typ, Cookie
/// und Abschluss. Die Version bleibt offen, damit ein neueres Protokoll den
/// Server nicht als offline erscheinen lässt.
fn is_state_response(msg: &[u8], cookie: u64) -> bool {
    msg.len() >= MIN_RESPONSE_LEN
        && msg[0..2] == MAGIC.to_le_bytes()
        && msg[2] == SERVER_STATE_RESPONSE
        && msg[4..12] == cookie.to_le_bytes()
        && msg.last() == Some(&TERMINATOR)
}

/// Ein Satisfactory-Server zum Testen, der jede gültige Anfrage beantwortet.
#[cfg(test)]
pub(crate) async fn spawn_fake_satisfactory() -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 64];
        while let Ok((n, from)) = socket.recv_from(&mut buf).await {
            let msg = &buf[..n];
            if n == POLL_LEN && msg[0..2] == MAGIC.to_le_bytes() && msg[2] == POLL_SERVER_STATE {
                let cookie = u64::from_le_bytes(msg[4..12].try_into().unwrap());
                let _ = socket.send_to(&tests::response(cookie), from).await;
            }
        }
    });
    addr
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::profile::find_builtin;

    /// Antwort nach Version 1: Zustand „Spielt“, keine Unterzustände, Name „Fabrik“.
    pub(crate) fn response(cookie: u64) -> Vec<u8> {
        let name = b"Fabrik";
        let mut msg = Vec::new();
        msg.extend_from_slice(&MAGIC.to_le_bytes());
        msg.push(SERVER_STATE_RESPONSE);
        msg.push(PROTOCOL_VERSION);
        msg.extend_from_slice(&cookie.to_le_bytes());
        msg.push(3); // Zustand: Spielt
        msg.extend_from_slice(&123_456u32.to_le_bytes()); // Changelist
        msg.extend_from_slice(&0u64.to_le_bytes()); // Flags
        msg.push(0); // Anzahl Unterzustände
        msg.extend_from_slice(&(name.len() as u16).to_le_bytes());
        msg.extend_from_slice(name);
        msg.push(TERMINATOR);
        msg
    }

    #[test]
    fn poll_request_matches_wire_format() {
        assert_eq!(
            poll_request(0x0102_0304_0506_0708),
            [0xD5, 0xF6, 0, 1, 8, 7, 6, 5, 4, 3, 2, 1, 1]
        );
    }

    #[test]
    fn accepts_response_with_matching_cookie() {
        assert!(is_state_response(&response(42), 42));
    }

    #[test]
    fn rejects_foreign_or_broken_responses() {
        assert!(!is_state_response(&response(42), 43), "falsches Cookie");

        let mut wrong_magic = response(42);
        wrong_magic[0] = 0;
        assert!(!is_state_response(&wrong_magic, 42), "falsches Magic");

        let mut wrong_type = response(42);
        wrong_type[2] = POLL_SERVER_STATE;
        assert!(!is_state_response(&wrong_type, 42), "Anfrage statt Antwort");

        let mut no_terminator = response(42);
        no_terminator.pop();
        assert!(!is_state_response(&no_terminator, 42), "ohne Abschluss");

        assert!(!is_state_response(&response(42)[..10], 42), "zu kurz");
    }

    #[test]
    fn only_satisfactory_has_a_query_port() {
        let satisfactory = find_builtin("satisfactory").unwrap();
        assert_eq!(
            query_port(&satisfactory.id, &satisfactory.ports),
            Some(7777)
        );
        let minecraft = find_builtin("minecraft").unwrap();
        assert_eq!(query_port(&minecraft.id, &minecraft.ports), None);
    }

    #[tokio::test]
    async fn running_server_answers() {
        let addr = spawn_fake_satisfactory().await;
        assert!(satisfactory_responds(addr, Duration::from_millis(500)).await);
    }

    #[tokio::test]
    async fn silent_port_counts_as_offline() {
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = silent.local_addr().unwrap();
        assert!(!satisfactory_responds(addr, Duration::from_millis(200)).await);
    }
}
