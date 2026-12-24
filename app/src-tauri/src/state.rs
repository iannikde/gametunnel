//! Zustand der App, den Tauri an die Befehle reicht.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gametunnel_core::app::GameTunnel;

use crate::commands::CommandError;

pub struct AppState {
    /// `Err` mit lesbarem Grund, wenn der Start fehlschlug (z. B. die
    /// Kommandozeile läuft schon). Die Oberfläche zeigt den Grund an.
    tunnel: Result<Arc<GameTunnel>, String>,
    /// Zuletzt geöffneter Einladungslink, bis die Oberfläche ihn abholt.
    pending_invite: Mutex<Option<String>>,
    /// Beenden läuft schon: kein zweites Aufräumen.
    quitting: AtomicBool,
    /// Nur das vom Updater geprüfte Manifest, nie URLs aus dem Webview.
    pub update: tokio::sync::Mutex<Option<serde_json::Value>>,
    pub browsers: tokio::sync::Mutex<crate::web::Sessions>,
    pub couch_preferences: Mutex<()>,
    /// Nur die Kennung und Originalgröße der letzten lokalen Vorschau.
    #[cfg(windows)]
    pub split_preview: tokio::sync::Mutex<Option<(u64, u32, u32)>>,
}

impl AppState {
    pub fn new(tunnel: Result<GameTunnel, String>) -> Self {
        Self {
            tunnel: tunnel.map(Arc::new),
            pending_invite: Mutex::new(None),
            quitting: AtomicBool::new(false),
            update: tokio::sync::Mutex::new(None),
            browsers: Default::default(),
            couch_preferences: Default::default(),
            #[cfg(windows)]
            split_preview: Default::default(),
        }
    }

    pub fn tunnel(&self) -> Result<&Arc<GameTunnel>, CommandError> {
        self.tunnel
            .as_ref()
            .map_err(|reason| CommandError::failed(format!("GameTunnel läuft nicht: {reason}")))
    }

    pub fn start_error(&self) -> Option<String> {
        self.tunnel.as_ref().err().cloned()
    }

    pub fn set_invite(&self, host_id: String) {
        *self
            .pending_invite
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(host_id);
    }

    pub fn take_invite(&self) -> Option<String> {
        self.pending_invite
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// `true` beim ersten Aufruf, danach `false`.
    pub fn begin_quit(&self) -> bool {
        !self.quitting.swap(true, Ordering::SeqCst)
    }
}
