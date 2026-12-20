//! Spielprofile: welche Ports ein Spiel braucht und wo die Adresse im Spiel hingehört.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Transportprotokoll eines Ports.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Tcp,
    Udp,
}

impl fmt::Display for Protocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tcp => f.write_str("TCP"),
            Self::Udp => f.write_str("UDP"),
        }
    }
}

/// Ein Port mit Protokoll, z. B. UDP 7777.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PortSpec {
    pub protocol: Protocol,
    pub port: u16,
}

impl PortSpec {
    pub const fn tcp(port: u16) -> Self {
        Self {
            protocol: Protocol::Tcp,
            port,
        }
    }

    pub const fn udp(port: u16) -> Self {
        Self {
            protocol: Protocol::Udp,
            port,
        }
    }
}

impl fmt::Display for PortSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.protocol, self.port)
    }
}

/// Ein Spiel mit seinen Ports.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameProfile {
    /// Kurzname, z. B. `satisfactory`.
    pub id: String,
    /// Anzeigename, z. B. „Satisfactory“.
    pub name: String,
    /// Alle Ports, der erste ist der Port der Adresse im Spiel.
    pub ports: Vec<PortSpec>,
    /// Kurzer Hinweis, wo die Adresse im Spiel hingehört.
    pub hint: String,
}

impl GameProfile {
    /// Port, der in der Adresse zum Kopieren steht.
    pub fn main_port(&self) -> Option<u16> {
        self.ports.first().map(|p| p.port)
    }
}

/// Kurzname des frei wählbaren Profils.
pub const CUSTOM_PROFILE_ID: &str = "custom";

/// Die eingebauten Spielprofile.
pub fn builtin_profiles() -> Vec<GameProfile> {
    fn profile(id: &str, name: &str, ports: Vec<PortSpec>, hint: &str) -> GameProfile {
        GameProfile {
            id: id.to_owned(),
            name: name.to_owned(),
            ports,
            hint: hint.to_owned(),
        }
    }
    vec![
        profile(
            "satisfactory",
            "Satisfactory",
            vec![
                PortSpec::udp(7777),
                PortSpec::tcp(7777),
                PortSpec::tcp(8888),
            ],
            "Server-Manager → Server hinzufügen. Adresse und Port getrennt einfügen.",
        ),
        profile(
            "minecraft",
            "Minecraft Java",
            vec![PortSpec::tcp(25565)],
            "Mehrspieler → Server hinzufügen → Serveradresse.",
        ),
        profile(
            "valheim",
            "Valheim",
            vec![PortSpec::udp(2456), PortSpec::udp(2457)],
            "Steam: Spiel beitreten → Server hinzufügen. Bei Crossplay den Beitrittscode aus Valheim nutzen.",
        ),
        profile(
            "factorio",
            "Factorio",
            vec![PortSpec::udp(34197)],
            "Mehrspieler → Mit Adresse verbinden.",
        ),
        profile(
            "terraria",
            "Terraria",
            vec![PortSpec::tcp(7777)],
            "Mehrspieler → Beitreten → Server hinzufügen. Adresse und Port getrennt einfügen.",
        ),
        profile(
            "zomboid",
            "Project Zomboid",
            vec![PortSpec::udp(16261), PortSpec::udp(16262)],
            "Beitreten → Favoriten → Server hinzufügen. IP und Port getrennt einfügen.",
        ),
    ]
}

/// Sucht ein eingebautes Profil nach Kurzname.
pub fn find_builtin(id: &str) -> Option<GameProfile> {
    builtin_profiles().into_iter().find(|p| p.id == id)
}

/// Baut ein eigenes Profil aus einer Portliste.
pub fn custom_profile(name: &str, ports: Vec<PortSpec>) -> GameProfile {
    GameProfile {
        id: CUSTOM_PROFILE_ID.to_owned(),
        name: name.to_owned(),
        ports,
        hint: "Adresse dort eintragen, wo das Spiel eine Server-IP verlangt.".to_owned(),
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PortParseError {
    #[error("„{0}“: erwartet tcp:PORT oder udp:PORT, z. B. udp:7777 oder udp:2456-2457")]
    Format(String),
    #[error("„{0}“ ist kein gültiger Port (1–65535)")]
    InvalidPort(String),
    #[error("Bereich „{0}“ ist leer oder zu groß (höchstens 100 Ports)")]
    InvalidRange(String),
}

/// Eine Portangabe wie `udp:7777` oder `udp:2456-2457`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortList(pub Vec<PortSpec>);

impl FromStr for PortList {
    type Err = PortParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut ports = Vec::new();
        for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            ports.extend(parse_port_part(part)?);
        }
        if ports.is_empty() {
            return Err(PortParseError::Format(s.to_owned()));
        }
        ports.sort();
        ports.dedup();
        Ok(Self(ports))
    }
}

fn parse_port_part(part: &str) -> Result<Vec<PortSpec>, PortParseError> {
    let (proto, range) = part
        .split_once(':')
        .ok_or_else(|| PortParseError::Format(part.to_owned()))?;
    let protocol = match proto.trim().to_ascii_lowercase().as_str() {
        "tcp" => Protocol::Tcp,
        "udp" => Protocol::Udp,
        _ => return Err(PortParseError::Format(part.to_owned())),
    };
    let parse = |p: &str| -> Result<u16, PortParseError> {
        match p.trim().parse::<u16>() {
            Ok(0) | Err(_) => Err(PortParseError::InvalidPort(p.trim().to_owned())),
            Ok(port) => Ok(port),
        }
    };
    let (start, end) = match range.split_once('-') {
        Some((a, b)) => (parse(a)?, parse(b)?),
        None => {
            let port = parse(range)?;
            (port, port)
        }
    };
    if end < start || end - start >= 100 {
        return Err(PortParseError::InvalidRange(range.to_owned()));
    }
    Ok((start..=end)
        .map(|port| PortSpec { protocol, port })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn satisfactory_needs_udp_and_two_tcp_ports() {
        let p = find_builtin("satisfactory").unwrap();
        assert_eq!(
            p.ports,
            vec![
                PortSpec::udp(7777),
                PortSpec::tcp(7777),
                PortSpec::tcp(8888)
            ]
        );
        assert_eq!(p.main_port(), Some(7777));
    }

    #[test]
    fn minecraft_is_tcp_25565() {
        assert_eq!(
            find_builtin("minecraft").unwrap().ports,
            vec![PortSpec::tcp(25565)]
        );
    }

    #[test]
    fn builtin_ids_are_unique() {
        let mut ids: Vec<_> = builtin_profiles().into_iter().map(|p| p.id).collect();
        let len = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), len);
    }

    #[test]
    fn parses_port_list_with_range() {
        let list: PortList = "udp:2456-2457, tcp:25565".parse().unwrap();
        assert_eq!(
            list.0,
            vec![
                PortSpec::tcp(25565),
                PortSpec::udp(2456),
                PortSpec::udp(2457)
            ]
        );
    }

    #[test]
    fn rejects_bad_port_lists() {
        assert!(matches!(
            "7777".parse::<PortList>(),
            Err(PortParseError::Format(_))
        ));
        assert!(matches!(
            "sctp:1".parse::<PortList>(),
            Err(PortParseError::Format(_))
        ));
        assert!(matches!(
            "tcp:0".parse::<PortList>(),
            Err(PortParseError::InvalidPort(_))
        ));
        assert!(matches!(
            "tcp:70000".parse::<PortList>(),
            Err(PortParseError::InvalidPort(_))
        ));
        assert!(matches!(
            "udp:10-1".parse::<PortList>(),
            Err(PortParseError::InvalidRange(_))
        ));
        assert!(matches!(
            "udp:1-500".parse::<PortList>(),
            Err(PortParseError::InvalidRange(_))
        ));
        assert!(matches!(
            "".parse::<PortList>(),
            Err(PortParseError::Format(_))
        ));
    }
}
