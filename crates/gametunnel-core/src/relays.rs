//! Relay-Liste aus `relays.toml` und Messung der Antwortzeiten.
//!
//! Die Datei liegt im Konfigurationsordner und lässt sich nach der
//! Installation ändern. Eine eigene Auswahl bleibt davon getrennt.

mod address;
pub(crate) use address::RelayDns;
mod own;
pub(crate) use own::RelayControl;
pub use own::RelayError;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh::{Endpoint, RelayConfig, RelayMap, RelayMode, RelayUrl};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::net::TcpStream;

/// Inhalt einer neu angelegten `relays.toml`.
pub const DEFAULT_RELAYS_TOML: &str = r#"# Relays für GameTunnel. Nur kostenlose Relays eintragen.
# Änderungen gelten ohne Neustart.

# Öffentliche Gratis-Relays von n0 (USA Ost und West, EU/Frankfurt, Asien).
use_defaults = true

# Bevorzugte Region. Entscheidend ist die gemessene Antwortzeit, iroh nimmt
# das schnellste Relay als Heimat-Relay. Aus Deutschland ist das meist Frankfurt.
prefer_region = "eu-central"

# Eigene oder weitere Gratis-Relays:
# [[relay]]
# url = "https://relay.example.org"
# region = "eu-central"
"#;

/// Einstellungen aus `relays.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RelaySettings {
    pub use_defaults: bool,
    pub prefer_region: Option<String>,
    #[serde(rename = "relay")]
    pub relays: Vec<RelayEntry>,
}

impl Default for RelaySettings {
    fn default() -> Self {
        Self {
            use_defaults: true,
            prefer_region: Some("eu-central".to_owned()),
            relays: Vec::new(),
        }
    }
}

/// Ein eigener Relay-Eintrag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayEntry {
    pub url: String,
    #[serde(default)]
    pub region: Option<String>,
}

#[derive(Debug, Error)]
pub enum RelaysError {
    #[error("relays.toml ist ungültig: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("Relay-Adresse „{url}“ ist ungültig: {reason}")]
    InvalidUrl { url: String, reason: String },
    #[error("relays.toml nicht lesbar: {0}")]
    Io(#[from] std::io::Error),
}

impl RelaySettings {
    pub fn parse(text: &str) -> Result<Self, RelaysError> {
        Ok(toml::from_str(text)?)
    }

    /// Liest `relays.toml` oder legt sie mit den Standardwerten an.
    pub fn load_or_create(path: &Path) -> Result<Self, RelaysError> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(path, DEFAULT_RELAYS_TOML)?;
                Self::parse(DEFAULT_RELAYS_TOML)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Alle Relay-Adressen dieser Einstellungen.
    pub fn urls(&self) -> Result<BTreeSet<RelayUrl>, RelaysError> {
        let mut urls: BTreeSet<RelayUrl> = if self.use_defaults {
            RelayMode::Default.relay_map().urls()
        } else {
            BTreeSet::new()
        };
        for entry in &self.relays {
            let url: RelayUrl = entry.url.parse().map_err(|e| RelaysError::InvalidUrl {
                url: entry.url.clone(),
                reason: format!("{e}"),
            })?;
            if url.scheme() != "https" && url.scheme() != "http" {
                return Err(RelaysError::InvalidUrl {
                    url: entry.url.clone(),
                    reason: "nur http:// oder https://".to_owned(),
                });
            }
            urls.insert(url);
        }
        Ok(urls)
    }

    /// Relay-Modus für den Endpoint. Ohne Relays bleibt nur der direkte Weg.
    pub fn relay_mode(&self) -> Result<RelayMode, RelaysError> {
        let urls = self.urls()?;
        if urls.is_empty() {
            return Ok(RelayMode::Disabled);
        }
        Ok(RelayMode::Custom(RelayMap::from_iter(urls)))
    }
}

/// Region eines bekannten n0-Relays anhand seines Namens.
pub fn region_of(url: &RelayUrl) -> Option<&'static str> {
    let host = url.host_str()?;
    let prefix = host.split('.').next()?;
    match prefix.split('-').next()? {
        "use1" => Some("us-east"),
        "usw1" => Some("us-west"),
        "euc1" => Some("eu-central"),
        "aps1" => Some("ap-south"),
        _ => None,
    }
}

/// Gleicht die Relays eines laufenden Endpoints an neue Einstellungen an.
pub async fn apply(
    endpoint: &Endpoint,
    old: &RelaySettings,
    new: &RelaySettings,
) -> Result<(), RelaysError> {
    let before = old.urls()?;
    let after = new.urls()?;
    replace(endpoint, &before, &after).await;
    Ok(())
}

async fn replace(endpoint: &Endpoint, before: &BTreeSet<RelayUrl>, after: &BTreeSet<RelayUrl>) {
    // Beim Wechsel immer zuerst den neuen Weg verfügbar machen.
    for url in after.difference(before) {
        endpoint
            .insert_relay(url.clone(), Arc::new(RelayConfig::from(url.clone())))
            .await;
    }
    for url in before.difference(after) {
        endpoint.remove_relay(url).await;
    }
}

/// Antwortzeit eines Relays (TCP-Verbindungsaufbau zu Port 443, bester von drei).
#[derive(Debug, Clone)]
pub struct RelayLatency {
    pub url: RelayUrl,
    pub region: Option<&'static str>,
    pub rtt: Result<Duration, String>,
}

/// Misst die Antwortzeit aller Relays der Einstellungen.
pub async fn measure_latencies(settings: &RelaySettings) -> Result<Vec<RelayLatency>, RelaysError> {
    let mut results = Vec::new();
    for url in settings.urls()? {
        let rtt = measure_one(&url).await;
        results.push(RelayLatency {
            region: region_of(&url),
            url,
            rtt,
        });
    }
    results.sort_by_key(|r| r.rtt.clone().unwrap_or(Duration::MAX));
    Ok(results)
}

async fn measure_one(url: &RelayUrl) -> Result<Duration, String> {
    let host = url
        .host_str()
        .ok_or_else(|| "keine Adresse".to_owned())?
        .trim_end_matches('.')
        .to_owned();
    let port = url.port_or_known_default().unwrap_or(443);
    let mut best: Option<Duration> = None;
    let mut last_err = String::new();
    for _ in 0..3 {
        let start = Instant::now();
        match tokio::time::timeout(
            Duration::from_secs(3),
            TcpStream::connect((host.as_str(), port)),
        )
        .await
        {
            Ok(Ok(_)) => {
                let rtt = start.elapsed();
                best = Some(best.map_or(rtt, |b| b.min(rtt)));
            }
            Ok(Err(e)) => last_err = e.to_string(),
            Err(_) => last_err = "Zeitüberschreitung".to_owned(),
        }
    }
    best.ok_or(last_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_file_uses_n0_relays_and_prefers_eu() {
        let settings = RelaySettings::parse(DEFAULT_RELAYS_TOML).unwrap();
        assert_eq!(settings, RelaySettings::default());
        let urls = settings.urls().unwrap();
        assert_eq!(urls.len(), 4);
        assert!(urls.iter().any(|u| region_of(u) == Some("eu-central")));
    }

    #[test]
    fn custom_relays_are_added() {
        let settings = RelaySettings::parse(
            "use_defaults = false\n[[relay]]\nurl = \"https://relay.example.org\"\nregion = \"eu-central\"\n",
        )
        .unwrap();
        let urls = settings.urls().unwrap();
        assert_eq!(urls.len(), 1);
        assert!(matches!(
            settings.relay_mode().unwrap(),
            RelayMode::Custom(_)
        ));
    }

    #[test]
    fn no_relays_means_direct_only() {
        let settings = RelaySettings::parse("use_defaults = false").unwrap();
        assert!(matches!(
            settings.relay_mode().unwrap(),
            RelayMode::Disabled
        ));
    }

    #[test]
    fn rejects_invalid_relay_url() {
        let settings =
            RelaySettings::parse("[[relay]]\nurl = \"ftp://relay.example.org\"\n").unwrap();
        assert!(matches!(
            settings.urls(),
            Err(RelaysError::InvalidUrl { .. })
        ));
        let settings = RelaySettings::parse("[[relay]]\nurl = \"kein url\"\n").unwrap();
        assert!(matches!(
            settings.urls(),
            Err(RelaysError::InvalidUrl { .. })
        ));
    }

    #[test]
    fn rejects_broken_toml() {
        assert!(matches!(
            RelaySettings::parse("use_defaults = ="),
            Err(RelaysError::Parse(_))
        ));
    }

    #[test]
    fn knows_n0_regions() {
        let url: RelayUrl = "https://euc1-1.relay.n0.iroh.link./".parse().unwrap();
        assert_eq!(region_of(&url), Some("eu-central"));
        let other: RelayUrl = "https://relay.example.org".parse().unwrap();
        assert_eq!(region_of(&other), None);
    }
}
