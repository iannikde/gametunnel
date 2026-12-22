//! Die Anzeige beschreibt ausschließlich das eigene Heimat-Relay dieses Rechners.
use gametunnel_core::relays::RelayError;
use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use crate::commands::CommandError;
use crate::state::AppState;

#[derive(Serialize, TS)]
#[ts(export)]
pub struct RelayView {
    url: Option<String>,
    connected: bool,
}

impl From<RelayError> for CommandError {
    fn from(error: RelayError) -> Self {
        match error {
            RelayError::InvalidAddress => Self::invalid(error.to_string()),
            _ => Self::failed(error.to_string()),
        }
    }
}

#[tauri::command]
pub fn relay_status(state: State<'_, AppState>) -> Result<RelayView, CommandError> {
    let (url, connected) = state.tunnel()?.relay_status();
    Ok(RelayView { url, connected })
}

#[tauri::command]
pub async fn relay_connect(
    state: State<'_, AppState>,
    url: String,
) -> Result<RelayView, CommandError> {
    state.tunnel()?.connect_relay(&url).await?;
    relay_status(state)
}

#[tauri::command]
pub async fn relay_disconnect(state: State<'_, AppState>) -> Result<RelayView, CommandError> {
    state.tunnel()?.disconnect_relay().await?;
    relay_status(state)
}
