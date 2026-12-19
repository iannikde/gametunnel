//! Kern von GameTunnel: Weiterleitung von TCP und UDP über iroh,
//! Spielprofile, Relays und Messung der Wege.
//!
//! Die Oberfläche (Tauri) und die Kommandozeile bauen beide auf diesem Kern auf.

pub mod endpoint;
pub mod forward;
pub mod net;
pub mod paths;
pub mod profile;
pub mod relays;
pub mod wire;

pub use endpoint::ALPN;
