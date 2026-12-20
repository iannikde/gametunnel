//! Wege einer Verbindung: direkt oder über Relay, Antwortzeit, Wechsel.
//!
//! Grundlage für Prüfpunkt 3 (Wegwechsel im laufenden Spiel) und
//! Prüfpunkt 4 (`direct_connection_rate`, Geschwindigkeit der Relays).

use std::fmt;
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, PathEvent};
use iroh::{Endpoint, TransportAddr};
use n0_future::StreamExt;
use serde::Serialize;

/// Art des gerade genutzten Wegs.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PathKind {
    Direct,
    Relay,
    Unknown,
}

impl fmt::Display for PathKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direct => f.write_str("direkt"),
            Self::Relay => f.write_str("Relay"),
            Self::Unknown => f.write_str("unbekannt"),
        }
    }
}

impl From<&TransportAddr> for PathKind {
    fn from(addr: &TransportAddr) -> Self {
        match addr {
            TransportAddr::Ip(_) => Self::Direct,
            TransportAddr::Relay(_) => Self::Relay,
            _ => Self::Unknown,
        }
    }
}

/// Der gerade genutzte Weg einer Verbindung.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PathSnapshot {
    pub kind: PathKind,
    /// Gegenstelle, z. B. `1.2.3.4:5678` oder die Relay-URL.
    pub remote: String,
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub rtt_ms: Option<u64>,
}

impl fmt::Display for PathSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} über {}", self.kind, self.remote)?;
        if let Some(rtt) = self.rtt_ms {
            write!(f, ", {rtt} ms")?;
        }
        Ok(())
    }
}

/// Liest den gerade ausgewählten Weg.
pub fn current_path(conn: &Connection) -> Option<PathSnapshot> {
    let paths = conn.paths();
    let selected = paths.iter().find(|p| p.is_selected())?;
    Some(PathSnapshot {
        kind: PathKind::from(selected.remote_addr()),
        remote: describe(selected.remote_addr()),
        rtt_ms: Some(selected.rtt().as_millis() as u64),
    })
}

fn describe(addr: &TransportAddr) -> String {
    match addr {
        TransportAddr::Ip(ip) => ip.to_string(),
        TransportAddr::Relay(url) => url.to_string(),
        other => format!("{other:?}"),
    }
}

/// Ein Wechsel des ausgewählten Wegs.
#[derive(Debug, Clone)]
pub struct PathSwitch {
    /// Zeit seit Beginn der Beobachtung.
    pub after: Duration,
    pub from: Option<PathKind>,
    pub to: PathKind,
    pub remote: String,
}

/// Beobachtet die Wegwechsel einer Verbindung, bis sie endet.
///
/// `on_switch` wird bei jedem neu ausgewählten Weg aufgerufen.
pub async fn watch_path_switches(conn: Connection, mut on_switch: impl FnMut(PathSwitch)) {
    let start = Instant::now();
    // Erst abonnieren, dann lesen: Ereignisse kommen erst ab dem Abonnieren,
    // ein Wechsel dazwischen ginge sonst verloren.
    let mut events = conn.path_events();
    let mut last = current_path(&conn).map(|p| p.kind);
    while let Some(event) = events.next().await {
        if let PathEvent::Selected { remote_addr, .. } = event {
            let to = PathKind::from(&remote_addr);
            on_switch(PathSwitch {
                after: start.elapsed(),
                from: last,
                to,
                remote: describe(&remote_addr),
            });
            last = Some(to);
        }
    }
}

/// Anteil der Verbindungen, die direkt wurden (iroh-Kennzahl
/// `num_conns_direct / num_conns_opened`). `None`, solange keine offen war.
pub fn direct_connection_rate(endpoint: &Endpoint) -> Option<f64> {
    let socket = &endpoint.metrics().socket;
    let opened = socket.num_conns_opened.get();
    (opened > 0).then(|| socket.num_conns_direct.get() as f64 / opened as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_kind_from_transport_addr() {
        let ip: TransportAddr = TransportAddr::Ip("1.2.3.4:5".parse().unwrap());
        assert_eq!(PathKind::from(&ip), PathKind::Direct);
        let relay = TransportAddr::Relay("https://euc1-1.relay.n0.iroh.link./".parse().unwrap());
        assert_eq!(PathKind::from(&relay), PathKind::Relay);
    }

    #[test]
    fn snapshot_display_is_german() {
        let s = PathSnapshot {
            kind: PathKind::Relay,
            remote: "https://relay/".into(),
            rtt_ms: Some(42),
        };
        assert_eq!(s.to_string(), "Relay über https://relay/, 42 ms");
    }
}
