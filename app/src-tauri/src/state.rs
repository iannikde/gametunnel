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
}

impl AppState {
    pub fn new(tunnel: Result<GameTunnel, String>) -> Self {
        Self {
            tunnel: tunnel.map(Arc::new),
            pending_invite: Mutex::new(None),
            quitting: AtomicBool::new(false),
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

    /// `true` beim ersten Aufruf, danach `false`.
    pub fn begin_quit(&self) -> bool {
        !self.quitting.swap(true, Ordering::SeqCst)
    }
}
