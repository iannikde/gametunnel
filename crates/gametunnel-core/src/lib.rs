//! Kern von GameTunnel: Weiterleitung von TCP und UDP über iroh,
//! Anmeldung, Server-Liste, Spielprofile, Relays und Messung der Wege.
//!
//! Die Oberfläche (Tauri) und die Kommandozeile bauen beide auf diesem Kern
//! auf, Einstieg ist [`app::GameTunnel`].

pub mod app;
pub mod auth;
pub mod browser_proxy;
pub mod chat;
pub mod config;
pub mod control;
pub mod couch;
pub mod detect;
pub mod endpoint;
pub mod forward;
pub mod friend;
pub mod host;
pub mod invite;
pub mod net;
pub mod paths;
pub mod profile;
pub mod query;
pub mod relays;
pub mod web;
pub mod wire;

pub use endpoint::ALPN;
