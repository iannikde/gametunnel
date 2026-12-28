//! Browser-Spiele sind pro Sitzung und Freund freigegeben. Ihre lokalen
//! Ziele sind keine gewöhnlichen Server und gelangen nie in die Portliste.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use iroh::EndpointId;
use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio_util::sync::CancellationToken;

use crate::couch::{CouchMode, Session, StreamFps, StreamResolution};
use crate::host::clean_name;
use crate::wire::StreamKind;

pub(crate) const MAX_WEB_GAMES: usize = 20;
pub(crate) const ID_LEN: usize = 32;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WebError {
    #[error("Bitte eine lokale Spieladresse mit gültigem Port angeben")]
    InvalidTarget,
    #[error("Dieses Browser-Spiel wurde bereits hinzugefügt")]
    Duplicate,
    #[error("Beende zuerst die laufende Couch-Koop-Runde")]
    CouchBusy,
    #[error("Es ist schon jemand eingeladen. Beende die Runde, um den Gast zu wechseln")]
    GuestBusy,
    #[error("Wähle für Split-Screen ein bis drei verschiedene Freunde aus")]
    InvalidSeats,
    #[error("Für diesen Freund ist in dieser Runde kein Platz vorgesehen")]
    Unassigned,
    #[error("Höchstens {MAX_WEB_GAMES} Browser-Spiele gleichzeitig")]
    TooManyGames,
    #[error("Das Browser-Spiel wurde bereits beendet")]
    UnknownGame,
    #[error("Dieser Freund ist gerade nicht verbunden")]
    Offline,
    #[error("Starte zuerst das Hosten, um Freunde einzuladen")]
    NotHosting,
    #[error("Dieser Freund braucht eine GameTunnel-Version mit Browser-Spielen")]
    Unsupported,
    #[error("Diese Einladung ist nicht mehr gültig")]
    Expired,
    #[error("Die Kennung konnte nicht erstellt werden")]
    Randomness,
    #[error("Aktiviere zuerst „Mich selbst einladen“ in den Einstellungen.")]
    SelfInviteDisabled,
    #[error(
        "Der Relay-Test konnte keine Verbindung aufbauen. Prüfe dein Relay und versuche es erneut."
    )]
    RelayUnavailable,
    #[error("Die Streamqualität konnte nicht gelesen werden")]
    ReadSettings,
    #[error("Die Streamqualität konnte nicht gespeichert werden")]
    SaveSettings,
}

pub(crate) fn random_id() -> Result<String, WebError> {
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| WebError::Randomness)?;
    Ok(format!("{:032x}", u128::from_be_bytes(id)))
}

/// Ein nur für diese Laufzeit eingerichtetes Spiel aus Sicht des Hosts.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WebGame {
    pub id: String,
    pub name: String,
    pub port: u16,
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub couch: Option<CouchMode>,
    // Nur lokal beim Host, in der Reihenfolge der Spieler ab Platz 2.
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split_guests: Option<Vec<String>>,
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_guests: Option<Vec<String>>,
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<StreamResolution>,
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<StreamFps>,
    #[cfg_attr(feature = "ts", ts(optional))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<bool>,
}

#[derive(Clone)]
pub(crate) enum WebTarget {
    Http(SocketAddr),
    Couch(Session),
}

/// Nur der eingeladene Freund erhält die Kennung, nie die Zieladresse.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebInvite {
    pub id: String,
    pub name: String,
}

pub(crate) struct HostedGame {
    pub info: WebGame,
    pub target: WebTarget,
    cancel: CancellationToken,
}

/// Lokale Vorschau auf dem Host-PC, unabhängig von Einladungen und Netzwerk.
#[derive(Clone)]
pub struct WebLocalAccess {
    pub(crate) target: WebTarget,
    pub(crate) cancel: CancellationToken,
}

impl WebLocalAccess {
    pub fn cancellation(&self) -> CancellationToken {
        self.cancel.child_token()
    }
}

impl HostedGame {
    pub fn new(name: &str, target: SocketAddr) -> Result<Self, WebError> {
        if target.port() == 0
            || !matches!(
                target.ip(),
                IpAddr::V4(Ipv4Addr::LOCALHOST) | IpAddr::V6(Ipv6Addr::LOCALHOST)
            )
        {
            return Err(WebError::InvalidTarget);
        }
        Ok(Self {
            info: WebGame {
                id: random_id()?,
                name: clean_name(name)
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "Browser-Spiel".into()),
                port: target.port(),
                couch: None,
                split_guests: None,
                full_guests: None,
                resolution: None,
                fps: None,
                paused: None,
            },
            target: WebTarget::Http(target),
            cancel: CancellationToken::new(),
        })
    }

    pub fn couch(session: Session) -> Result<Self, WebError> {
        let name = match session.mode() {
            CouchMode::Pong => "Couch-Koop · Doppel-Pong",
            CouchMode::Window => "Couch-Koop · Spielfenster",
            CouchMode::Split => "Couch-Koop · Split-Screen",
        };
        let split_guests = (session.mode() == CouchMode::Split)
            .then(|| session.split_guests().map(ToString::to_string).collect());
        Ok(Self {
            info: WebGame {
                id: random_id()?,
                name: name.into(),
                port: 0,
                couch: Some(session.mode()),
                split_guests,
                full_guests: (!session.full_guests().is_empty()).then(|| {
                    session
                        .full_guests()
                        .iter()
                        .map(ToString::to_string)
                        .collect()
                }),
                resolution: (session.mode() != CouchMode::Pong).then(|| session.resolution()),
                fps: Some(session.fps()),
                paused: Some(session.paused()),
            },
            cancel: session.cancellation(),
            target: WebTarget::Couch(session),
        })
    }

    pub fn local_access(&self) -> WebLocalAccess {
        WebLocalAccess {
            target: self.target.clone(),
            cancel: self.cancel.child_token(),
        }
    }

    pub fn grant(
        &self,
        friend_id: &EndpointId,
        session: &CancellationToken,
    ) -> Result<WebGrant, WebError> {
        let (target, name) = match &self.target {
            WebTarget::Couch(room) if room.stopped() => return Err(WebError::UnknownGame),
            WebTarget::Couch(room) if room.mode() == CouchMode::Split => {
                let (guest, player) = room.guest_view(friend_id)?;
                (
                    WebTarget::Couch(guest),
                    format!("Split-Screen · Spieler {player}"),
                )
            }
            _ => (self.target.clone(), self.info.name.clone()),
        };
        Ok(WebGrant {
            game_id: self.info.id.clone(),
            invite: WebInvite {
                id: random_id()?,
                name,
            },
            target,
            cancel: session.child_token(),
        })
    }
}

impl Drop for HostedGame {
    fn drop(&mut self) {
        if let WebTarget::Couch(session) = &self.target {
            session.stop();
        }
        self.cancel.cancel();
    }
}

/// Auf dem Host je Verbindung getrennt. Nur die Einladung geht über die Leitung.
pub(crate) struct WebGrant {
    pub game_id: String,
    pub invite: WebInvite,
    pub target: WebTarget,
    pub cancel: CancellationToken,
}

pub(crate) fn valid_invites(invites: &[WebInvite]) -> bool {
    invites.len() <= MAX_WEB_GAMES
        && invites.iter().enumerate().all(|(index, invite)| {
            invite.id.len() == ID_LEN
                && invite.id.bytes().all(|c| c.is_ascii_hexdigit())
                && clean_name(&invite.name).as_ref() == Some(&invite.name)
                && !invites[..index].iter().any(|other| other.id == invite.id)
        })
}

/// An eine Einladung und die angemeldete Verbindung des Freundes gebunden.
#[derive(Clone)]
pub struct WebAccess {
    conn: Connection,
    id: String,
    cancel: CancellationToken,
    // Beim letzten lokalen Browserzugriff auch beide Test-Endpunkte beenden.
    _test_guard: Option<std::sync::Arc<tokio_util::sync::DropGuard>>,
}

impl WebAccess {
    pub(crate) fn relay_test(conn: Connection, grant: &WebGrant) -> Self {
        Self {
            conn,
            id: grant.invite.id.clone(),
            cancel: grant.cancel.clone(),
            _test_guard: Some(std::sync::Arc::new(grant.cancel.clone().drop_guard())),
        }
    }

    pub(crate) fn find(access: &[Self], id: &str) -> Option<Self> {
        access
            .iter()
            .find(|a| a.id == id && !a.cancel.is_cancelled() && a.conn.close_reason().is_none())
            .cloned()
    }

    /// Bestehende Spiele laufen bei Einladungen zu anderen Spielen weiter.
    pub(crate) fn update(
        access: &mut Vec<Self>,
        invites: &[WebInvite],
        conn: &Connection,
        session: &CancellationToken,
    ) {
        access.retain(|a| {
            if invites.iter().any(|invite| invite.id == a.id) {
                return true;
            }
            a.cancel.cancel();
            false
        });
        for invite in invites {
            if !access.iter().any(|a| a.id == invite.id) {
                access.push(Self {
                    conn: conn.clone(),
                    id: invite.id.clone(),
                    cancel: session.child_token(),
                    _test_guard: None,
                });
            }
        }
    }

    pub fn cancellation(&self) -> CancellationToken {
        self.cancel.child_token()
    }

    /// Öffnet nur den HTTP-Kanal, ohne dem Freund ein Ziel zur Wahl zu lassen.
    pub async fn open(&self) -> io::Result<(SendStream, RecvStream)> {
        let open = async {
            let (mut send, recv) = self.conn.open_bi().await.map_err(io::Error::other)?;
            let mut header = [StreamKind::Web as u8; ID_LEN + 1];
            header[1..].copy_from_slice(self.id.as_bytes());
            send.write_all(&header).await.map_err(io::Error::other)?;
            Ok((send, recv))
        };
        tokio::select! {
            biased;
            _ = self.cancel.cancelled() => Err(io::Error::other(WebError::Expired)),
            result = tokio::time::timeout(Duration::from_secs(10), open) => {
                result.map_err(|_| io::ErrorKind::TimedOut)?
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_targets_only_allow_exact_localhost_addresses_and_nonzero_ports() {
        for addr in ["127.0.0.1:1", "[::1]:65535"] {
            assert!(HostedGame::new("Spiel", addr.parse().unwrap()).is_ok());
        }
        for addr in [
            "127.0.0.1:0",
            "127.0.0.2:5173",
            "192.168.0.1:8080",
            "0.0.0.0:80",
            "[::ffff:127.0.0.1]:80",
            "[::]:80",
        ] {
            assert!(matches!(
                HostedGame::new("Spiel", addr.parse().unwrap()),
                Err(WebError::InvalidTarget)
            ));
        }
    }

    #[test]
    fn web_invite_lists_are_bounded_and_unambiguous() {
        let session = CancellationToken::new();
        let id = iroh::SecretKey::generate().public();
        let game = HostedGame::new("Spiel", "127.0.0.1:5173".parse().unwrap()).unwrap();
        let mut invites = (0..MAX_WEB_GAMES)
            .map(|_| game.grant(&id, &session).unwrap().invite)
            .collect::<Vec<_>>();
        assert!(valid_invites(&invites));
        invites.push(game.grant(&id, &session).unwrap().invite);
        assert!(!valid_invites(&invites));
        invites.pop();
        invites[0] = invites[1].clone();
        assert!(!valid_invites(&invites));
        invites[0].id = "x".repeat(ID_LEN);
        assert!(!valid_invites(&invites));
        invites[0].id = "0".repeat(ID_LEN - 1);
        assert!(!valid_invites(&invites));
        invites[0].id = random_id().unwrap();
        invites[0].name.push('\n');
        assert!(!valid_invites(&invites));
    }
}
