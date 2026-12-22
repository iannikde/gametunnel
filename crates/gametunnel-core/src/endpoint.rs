//! iroh-Endpoint: Identität und Aufbau.

use std::io;
use std::path::Path;

use iroh::endpoint::{BindError, PortmapperConfig, QuicTransportConfig, VarInt, presets};
use iroh::{Endpoint, RelayMode, SecretKey};

/// ALPN des GameTunnel-Protokolls. Eine neue Hauptversion bekommt ein neues ALPN.
pub const ALPN: &[u8] = b"gametunnel/1";

/// Höchstzahl gleichzeitiger TCP-Verbindungen je Freund.
const MAX_STREAMS: u32 = 512;

/// Lädt den Schlüssel dieser Installation oder legt beim ersten Start einen an.
///
/// Der öffentliche Teil ist die Endpoint-ID (Host-ID). Wer die Datei hat, kann
/// sich als dieser Rechner ausgeben, deshalb ist sie nur für den Nutzer lesbar.
pub fn load_or_create_secret_key(path: &Path) -> io::Result<SecretKey> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let bytes: [u8; 32] = bytes.as_slice().try_into().map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "Schlüsseldatei ist beschädigt")
            })?;
            Ok(SecretKey::from_bytes(&bytes))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let key = SecretKey::generate();
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            write_private(path, &key.to_bytes())?;
            Ok(key)
        }
        Err(e) => Err(e),
    }
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Unter Windows liegt die Datei in %APPDATA% des Nutzers, das andere
    // Nutzer standardmäßig nicht lesen dürfen.
    std::fs::write(path, bytes)
}

/// Einstellungen für den Endpoint.
#[derive(Debug, Clone)]
pub struct EndpointOptions {
    pub secret_key: SecretKey,
    pub relay_mode: RelayMode,
    /// Nimmt eingehende GameTunnel-Verbindungen an (Host).
    pub accept: bool,
    /// Nur über Relays verbinden, keine direkten Wege (zum Messen der Relays).
    pub relay_only: bool,
}

/// Baut den Endpoint mit n0-Adresssuche und den gewählten Relays.
pub async fn bind_endpoint(options: EndpointOptions) -> Result<Endpoint, BindError> {
    bind_with_dns(options, None).await
}

pub(crate) async fn bind_with_dns(
    options: EndpointOptions,
    resolver: Option<iroh::dns::DnsResolver>,
) -> Result<Endpoint, BindError> {
    let alpns = if options.accept {
        vec![ALPN.to_vec()]
    } else {
        Vec::new()
    };
    let mut builder = Endpoint::builder(presets::N0)
        .secret_key(options.secret_key)
        .relay_mode(options.relay_mode)
        .alpns(alpns)
        .transport_config(transport_config())
        // Anforderung 2: keine Portfreigabe am Router, auch kein UPnP/NAT-PMP/PCP.
        // Das `portmapper`-Feature ist zusätzlich beim Bauen abgeschaltet.
        .portmapper_config(PortmapperConfig::Disabled);
    if let Some(resolver) = resolver {
        builder = builder.dns_resolver(resolver);
    }
    if options.relay_only {
        builder = builder.clear_ip_transports();
    }
    builder.bind().await
}

/// QUIC-Einstellungen: genug Streams für viele TCP-Verbindungen.
pub fn transport_config() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(VarInt::from_u32(MAX_STREAMS))
        .max_concurrent_uni_streams(VarInt::from_u32(MAX_STREAMS))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_key_survives_restart() {
        let dir = std::env::temp_dir().join(format!("gametunnel-key-{}", std::process::id()));
        let path = dir.join("key");
        let _ = std::fs::remove_dir_all(&dir);
        let first = load_or_create_secret_key(&path).unwrap();
        let second = load_or_create_secret_key(&path).unwrap();
        assert_eq!(first.public(), second.public());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_corrupt_key_file() {
        let dir = std::env::temp_dir().join(format!("gametunnel-badkey-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key");
        std::fs::write(&path, b"zu kurz").unwrap();
        let err = load_or_create_secret_key(&path).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
