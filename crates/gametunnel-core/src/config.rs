//! Gespeicherte Einstellungen im Konfigurationsordner.
//!
//! Windows: `%APPDATA%\GameTunnel\`. Alle Dateien sind TOML und lesbar.
//!
//! | Datei | Inhalt |
//! |---|---|
//! | `key` | Schlüssel dieser Installation (Endpoint-ID) |
//! | `relays.toml` | Relay-Liste |
//! | `host.toml` | Name, Passwortschlüssel und Server des Hosts |
//! | `allowlist.toml` | Freunde, die sich schon angemeldet haben |
//! | `friend.toml` | Hosts, denen man beitritt |

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use iroh::EndpointId;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::auth::PasswordKey;
use crate::profile::PortSpec;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} ist ungültig: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("Einstellungen nicht speicherbar: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("kein Konfigurationsordner gefunden")]
    NoConfigDir,
}

/// Der Konfigurationsordner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigDir(PathBuf);

impl ConfigDir {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    /// Standardort: Windows `%APPDATA%\GameTunnel`, macOS
    /// `~/Library/Application Support/GameTunnel`.
    pub fn default_location() -> Result<Self, ConfigError> {
        dirs::config_dir()
            .map(|d| Self(d.join("GameTunnel")))
            .ok_or(ConfigError::NoConfigDir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn key(&self) -> PathBuf {
        self.0.join("key")
    }

    pub fn relays(&self) -> PathBuf {
        self.0.join("relays.toml")
    }

    pub fn host(&self) -> PathBuf {
        self.0.join("host.toml")
    }

    pub fn allowlist(&self) -> PathBuf {
        self.0.join("allowlist.toml")
    }

    pub fn friend(&self) -> PathBuf {
        self.0.join("friend.toml")
    }
}

/// Liest eine TOML-Datei, fehlt sie, gilt der Standardwert.
pub fn load_toml<T: DeserializeOwned + Default>(path: &Path) -> Result<T, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(source) => Err(ConfigError::Io {
            path: path.to_owned(),
            source,
        }),
    }
}

/// Schreibt eine TOML-Datei. Erst in eine Nachbardatei, dann umbenennen,
/// damit bei einem Absturz keine halbe Datei übrig bleibt.
pub fn save_toml<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfigError> {
    let text = toml::to_string_pretty(value)?;
    let io = |source| ConfigError::Io {
        path: path.to_owned(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

/// Sekunden seit 1970, für Zeitstempel in den Dateien.
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Name des angemeldeten Nutzers als Vorschlag für den Anzeigenamen.
pub fn default_display_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Spieler".to_owned())
}

/// Einstellungen des Hosts (`host.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostConfig {
    /// Anzeigename, den Freunde sehen.
    pub name: String,
    /// Bietet die App beim Start Server an?
    pub enabled: bool,
    /// Aus dem Passwort abgeleiteter Schlüssel, nie das Passwort selbst.
    pub password_key: Option<PasswordKey>,
    /// Feste Adresse des Spielservers. Leer: LAN-Adresse dieses Rechners.
    pub target_ip: Option<IpAddr>,
    #[serde(rename = "server")]
    pub servers: Vec<ServerConfig>,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            name: default_display_name(),
            enabled: false,
            password_key: None,
            target_ip: None,
            servers: Vec::new(),
        }
    }
}

/// Ein angebotener Server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConfig {
    pub id: String,
    pub name: String,
    pub profile_id: String,
    pub ports: Vec<PortSpec>,
}

/// Freunde, die sich schon angemeldet haben (`allowlist.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Allowlist {
    #[serde(rename = "friend")]
    pub friends: Vec<AllowedFriend>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowedFriend {
    pub id: EndpointId,
    pub name: String,
    pub added_unix: u64,
}

impl Allowlist {
    pub fn contains(&self, id: &EndpointId) -> bool {
        self.friends.iter().any(|f| &f.id == id)
    }

    /// Trägt einen Freund ein oder aktualisiert seinen Namen.
    pub fn insert(&mut self, id: EndpointId, name: &str) {
        match self.friends.iter_mut().find(|f| f.id == id) {
            Some(f) => f.name = name.to_owned(),
            None => self.friends.push(AllowedFriend {
                id,
                name: name.to_owned(),
                added_unix: now_unix(),
            }),
        }
    }

    pub fn remove(&mut self, id: &EndpointId) -> bool {
        let before = self.friends.len();
        self.friends.retain(|f| &f.id != id);
        self.friends.len() != before
    }
}

/// Einstellungen des Freundes (`friend.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FriendConfig {
    /// Anzeigename, den der Host sieht.
    pub name: String,
    #[serde(rename = "host")]
    pub hosts: Vec<KnownHost>,
}

impl Default for FriendConfig {
    fn default() -> Self {
        Self {
            name: default_display_name(),
            hosts: Vec::new(),
        }
    }
}

/// Ein Host, dem der Freund beitritt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownHost {
    pub id: EndpointId,
    /// Name des Hosts, wie er sich zuletzt gemeldet hat.
    pub name: String,
    /// N in 127.0.0.N.
    pub loopback: u8,
}

impl FriendConfig {
    /// Nächste freie Loopback-Nummer ab 2.
    pub fn next_loopback(&self) -> u8 {
        (2..=254u8)
            .find(|n| !self.hosts.iter().any(|h| h.loopback == *n))
            .unwrap_or(254)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gametunnel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn missing_file_gives_default() {
        let dir = temp_dir("missing");
        let cfg: HostConfig = load_toml(&dir.join("host.toml")).unwrap();
        assert_eq!(cfg, HostConfig::default());
    }

    #[test]
    fn host_config_roundtrip() {
        let dir = temp_dir("host");
        let path = ConfigDir::new(&dir).host();
        let cfg = HostConfig {
            name: "Alex".into(),
            enabled: true,
            password_key: Some(PasswordKey([7; 32])),
            target_ip: Some("192.168.1.5".parse().unwrap()),
            servers: vec![ServerConfig {
                id: "s1".into(),
                name: "Minecraft".into(),
                profile_id: "minecraft".into(),
                ports: vec![PortSpec::tcp(25565)],
            }],
        };
        save_toml(&path, &cfg).unwrap();
        assert_eq!(load_toml::<HostConfig>(&path).unwrap(), cfg);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn broken_file_is_reported() {
        let dir = temp_dir("broken");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("host.toml");
        std::fs::write(&path, "name = = 1").unwrap();
        assert!(matches!(
            load_toml::<HostConfig>(&path),
            Err(ConfigError::Parse { .. })
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn allowlist_insert_update_remove() {
        let id = SecretKey::generate().public();
        let mut list = Allowlist::default();
        list.insert(id, "Max");
        list.insert(id, "Maximilian");
        assert_eq!(list.friends.len(), 1);
        assert_eq!(list.friends[0].name, "Maximilian");
        assert!(list.contains(&id));
        assert!(list.remove(&id));
        assert!(!list.remove(&id));
    }

    #[test]
    fn allowlist_roundtrip_keeps_ids() {
        let dir = temp_dir("allow");
        let path = dir.join("allowlist.toml");
        let mut list = Allowlist::default();
        list.insert(SecretKey::generate().public(), "Max");
        save_toml(&path, &list).unwrap();
        assert_eq!(load_toml::<Allowlist>(&path).unwrap(), list);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn next_loopback_skips_used_numbers() {
        let mut cfg = FriendConfig::default();
        assert_eq!(cfg.next_loopback(), 2);
        cfg.hosts.push(KnownHost {
            id: SecretKey::generate().public(),
            name: "A".into(),
            loopback: 2,
        });
        assert_eq!(cfg.next_loopback(), 3);
    }
}
