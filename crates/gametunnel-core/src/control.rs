//! Steuerkanal zwischen Freund und Host.
//!
//! Der Freund öffnet ihn als ersten bidirektionalen Stream (Art-Byte 0).
//! Nachrichten sind JSON mit vorangestellter Länge (u32, Big Endian).
//!
//! Ablauf:
//! 1. Freund → `Hello` (bekannt oder mit SPAKE2-Nachricht)
//! 2. Host → `Challenge` (nur mit Passwort), Freund → `Confirm`
//! 3. Host → `Welcome` mit Server-Liste oder `Denied`
//! 4. danach: Host → `Servers` bei jeder Änderung, `Ping`/`Pong` als Lebenszeichen
//! 5. Nur nach ausdrücklichem Angebot im `Hello`: Host → `WebInvites`
//!
//! Hostet der Host gerade nicht, sehen sich gespeicherte Freunde trotzdem als
//! online: `presence_supported` im `Hello`, `presence_only` im `Welcome`. Eine
//! solche Sitzung gibt nichts frei. Beim Umschalten verbindet sich der Freund neu.

use iroh::endpoint::{RecvStream, SendStream};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::profile::PortSpec;
use crate::web::WebInvite;

/// Version des Steuerprotokolls.
pub const PROTOCOL_VERSION: u32 = 1;

/// Größte erlaubte Nachricht.
const MAX_MESSAGE: usize = 256 * 1024;

/// Die selbst gemeldete App-Version dient nur zur Anzeige. Auch ein
/// unerwarteter JSON-Typ darf die Anmeldung nicht verhindern.
fn read_app_version<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let serde_json::Value::String(raw) = serde_json::Value::deserialize(deserializer)? else {
        return Ok(None);
    };
    if raw.len() > 32 {
        return Ok(None);
    }
    let Ok(version) = semver::Version::parse(&raw) else {
        return Ok(None);
    };
    let experimental = version
        .pre
        .strip_prefix("experimental.")
        .is_some_and(|number| {
            !number.starts_with('0') && number.bytes().all(|b| b.is_ascii_digit())
        });
    Ok((version.build.is_empty() && (version.pre.is_empty() || experimental)).then_some(raw))
}

/// Nachrichten vom Freund an den Host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FriendMessage {
    Hello {
        version: u32,
        #[serde(
            default,
            deserialize_with = "read_app_version",
            skip_serializing_if = "Option::is_none"
        )]
        app_version: Option<String>,
        /// Selbst gewählter Anzeigename, standardmäßig „Spieler“.
        name: String,
        auth: HelloAuth,
        /// Vor der Einführung von Browser-Spielen fehlte dieses Feld.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        web_supported: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        chat_supported: bool,
        /// Versteht eine Sitzung ohne Freigaben. Ältere Freunde weist der Host
        /// weiterhin mit `NotHosting` ab.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        presence_supported: bool,
    },
    Confirm {
        mac: Vec<u8>,
    },
    Ping,
}

/// Wie sich der Freund ausweist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum HelloAuth {
    /// Der Freund war schon einmal da (steht in der Allowlist).
    Known,
    /// Erste Anmeldung mit Passwort.
    Password { spake: Vec<u8> },
}

/// Nachrichten vom Host an den Freund.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HostMessage {
    Challenge {
        spake: Vec<u8>,
    },
    Welcome {
        host_name: String,
        #[serde(
            default,
            deserialize_with = "read_app_version",
            skip_serializing_if = "Option::is_none"
        )]
        app_version: Option<String>,
        servers: Vec<ServerInfo>,
        /// Bestätigung des Hosts, nur nach einer Passwort-Anmeldung.
        confirm: Option<Vec<u8>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        chat_supported: bool,
        /// Der Host ist da, hostet aber gerade nicht. `servers` ist dann leer.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        presence_only: bool,
    },
    Denied {
        reason: DenyReason,
    },
    Servers {
        servers: Vec<ServerInfo>,
    },
    WebInvites {
        invites: Vec<WebInvite>,
    },
    Pong,
    /// Der Host hat diesen Freund entfernt.
    Removed,
}

/// Grund einer Abweisung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DenyReason {
    /// Unbekannter Freund, Passwort nötig.
    PasswordRequired,
    WrongPassword,
    /// Der Host hat noch kein Passwort festgelegt.
    NoPassword,
    /// Zu viele Fehlversuche, später erneut versuchen.
    TooManyAttempts,
    /// Der Host bietet gerade nichts an.
    NotHosting,
    /// Andere Protokollversion, App aktualisieren.
    VersionMismatch,
}

impl DenyReason {
    /// Erklärung für die Oberfläche.
    pub fn message(self) -> &'static str {
        match self {
            Self::PasswordRequired => "Passwort nötig",
            Self::WrongPassword => "Passwort falsch",
            Self::NoPassword => "Der Host hat noch kein Passwort festgelegt",
            Self::TooManyAttempts => "Zu viele Fehlversuche, bitte in 15 Minuten erneut versuchen",
            Self::NotHosting => "Der Host bietet gerade keine Server an",
            Self::VersionMismatch => "Andere App-Version, bitte beide aktualisieren",
        }
    }
}

/// Ein Server, den der Host anbietet.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub id: String,
    pub name: String,
    pub profile_id: String,
    pub hint: String,
    pub ports: Vec<PortSpec>,
    pub status: ServerStatus,
}

impl ServerInfo {
    pub fn main_port(&self) -> Option<u16> {
        self.ports.first().map(|p| p.port)
    }
}

/// Ob der Spielserver gerade läuft.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Online,
    Offline,
    /// Nur UDP-Ports, lässt sich von außen nicht sicher prüfen.
    Unknown,
}

#[derive(Debug, Error)]
pub enum ControlError {
    #[error("Steuerkanal geschlossen")]
    Closed,
    #[error("Steuerkanal: {0}")]
    Io(String),
    #[error("Nachricht zu groß ({0} Bytes)")]
    TooLarge(usize),
    #[error("Nachricht unlesbar: {0}")]
    Decode(#[from] serde_json::Error),
}

/// Schreibt eine Nachricht.
pub async fn write_message<T: Serialize>(
    send: &mut SendStream,
    msg: &T,
) -> Result<(), ControlError> {
    let body = serde_json::to_vec(msg)?;
    if body.len() > MAX_MESSAGE {
        return Err(ControlError::TooLarge(body.len()));
    }
    let len = (body.len() as u32).to_be_bytes();
    send.write_all(&len)
        .await
        .map_err(|e| ControlError::Io(e.to_string()))?;
    send.write_all(&body)
        .await
        .map_err(|e| ControlError::Io(e.to_string()))
}

/// Liest eine Nachricht.
pub async fn read_message<T: DeserializeOwned>(recv: &mut RecvStream) -> Result<T, ControlError> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len).await.map_err(map_read_error)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(ControlError::TooLarge(len));
    }
    let mut body = vec![0u8; len];
    recv.read_exact(&mut body).await.map_err(map_read_error)?;
    Ok(serde_json::from_slice(&body)?)
}

fn map_read_error(e: iroh::endpoint::ReadExactError) -> ControlError {
    match e {
        iroh::endpoint::ReadExactError::FinishedEarly(_) => ControlError::Closed,
        other => ControlError::Io(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn both_sides_keep_only_recognised_app_versions() {
        for value in ["0.3.0", "0.3.1-experimental.2", env!("CARGO_PKG_VERSION")] {
            assert_versions(json!(value), Some(value));
        }
        for value in [
            Value::Null,
            json!(true),
            json!(2),
            json!({"version":"0.3.0"}),
            json!(["0.3.0"]),
            json!(""),
            json!("0.3"),
            json!("0.3.0\n"),
            json!("0.3.0+build"),
            json!("0.3.0-experimental.0"),
            json!("0.3.0-experimental.01"),
            json!("0.3.0-experimental.1.1"),
            json!("0.3.0-beta.1"),
            json!("0.3.0-experimental.12345678901234567890"),
        ] {
            assert_versions(value, None);
        }
    }

    fn assert_versions(value: Value, expected: Option<&str>) {
        let hello = json!({"type":"hello","version":1,"name":"Max","auth":{"mode":"known"},"app_version":value});
        let welcome = json!({"type":"welcome","host_name":"Alex","servers":[],"app_version":value});
        assert!(
            matches!(
                serde_json::from_value(hello),
                Ok(FriendMessage::Hello { app_version, .. }) if app_version.as_deref() == expected
            ),
            "Hello: {value}"
        );
        assert!(
            matches!(
                serde_json::from_value(welcome),
                Ok(HostMessage::Welcome { app_version, .. }) if app_version.as_deref() == expected
            ),
            "Welcome: {value}"
        );
    }

    #[test]
    fn messages_use_readable_json() {
        let hello = FriendMessage::Hello {
            version: PROTOCOL_VERSION,
            app_version: None,
            name: "Max".into(),
            auth: HelloAuth::Known,
            web_supported: false,
            chat_supported: false,
            presence_supported: false,
        };
        let json = serde_json::to_string(&hello).unwrap();
        assert_eq!(
            json,
            r#"{"type":"hello","version":1,"name":"Max","auth":{"mode":"known"}}"#
        );
        assert_eq!(serde_json::from_str::<FriendMessage>(&json).unwrap(), hello);
    }

    #[test]
    fn old_welcome_means_hosting_without_chat() {
        let wire = r#"{"type":"welcome","host_name":"Alex","servers":[],"confirm":null}"#;
        let msg = serde_json::from_str::<HostMessage>(wire).unwrap();
        assert!(matches!(
            msg,
            HostMessage::Welcome {
                app_version: None,
                chat_supported: false,
                presence_only: false,
                ..
            }
        ));
        assert_eq!(serde_json::to_string(&msg).unwrap(), wire);
    }

    #[test]
    fn welcome_roundtrip() {
        let msg = HostMessage::Welcome {
            host_name: "Alex".into(),
            app_version: Some("0.3.1-experimental.2".into()),
            servers: vec![ServerInfo {
                id: "s1".into(),
                name: "Satisfactory".into(),
                profile_id: "satisfactory".into(),
                hint: "Server-Manager".into(),
                ports: vec![PortSpec::udp(7777), PortSpec::tcp(7777)],
                status: ServerStatus::Online,
            }],
            confirm: Some(vec![1, 2, 3]),
            chat_supported: true,
            presence_only: true,
        };
        let json = serde_json::to_vec(&msg).unwrap();
        assert_eq!(serde_json::from_slice::<HostMessage>(&json).unwrap(), msg);
    }

    #[test]
    fn deny_reasons_have_german_text() {
        assert_eq!(DenyReason::WrongPassword.message(), "Passwort falsch");
    }
}
