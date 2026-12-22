//! HTTPS-Identität des Gast-PCs. Nur der ausdrückliche Einrichtungsbefehl
//! darf das Vertrauen in ein neues Zertifikat ändern.

use std::sync::Arc;
use tokio_rustls::rustls::ServerConfig;

#[cfg(any(windows, test))]
mod certificate;
#[cfg(windows)]
mod windows;

// Alle Plattformen exportieren dieselbe Schnittstelle für die Oberfläche.
#[derive(Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
#[allow(dead_code, reason = "Je Plattform tritt nur ein Teil der Zustände auf")]
pub enum HttpsStatus {
    Missing,
    Ready,
    Renew,
    Unsupported,
}

pub struct Identity {
    /// Für jede Freigabe kommt genau ein weiteres Label vor diesen Namen.
    pub suffix: String,
    pub tls: Arc<ServerConfig>,
}

#[cfg(windows)]
pub use windows::{install, load, remove, status};

#[cfg(not(windows))]
pub use unsupported::{install, load, remove, status};

#[cfg(not(windows))]
mod unsupported {
    use super::{HttpsStatus, Identity};
    use std::path::Path;

    const LIMIT: &str =
        "Lokales HTTPS zum Mitspielen ist unter Windows verfügbar. Hosten geht auch hier.";

    pub fn status(_: &Path) -> Result<HttpsStatus, String> {
        Ok(HttpsStatus::Unsupported)
    }

    pub fn install(_: &Path) -> Result<(), String> {
        Err(LIMIT.into())
    }

    pub fn remove(_: &Path) -> Result<(), String> {
        Err(LIMIT.into())
    }

    pub fn load(_: &Path) -> Result<Identity, String> {
        Err(LIMIT.into())
    }
}

#[cfg(test)]
pub fn for_test() -> (Identity, Vec<u8>) {
    let record = certificate::Record::issue().expect("Testzertifikat erstellen");
    let der = record.der.clone();
    let identity = record
        .into_identity()
        .expect("Testzertifikat laden")
        .expect("Testzertifikat ist gültig");
    (identity, der)
}
