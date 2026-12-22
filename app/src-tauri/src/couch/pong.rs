//! Die lokale Pong-Auswahl ändert weder die Netzfreigaben noch das Protokoll.
use crate::{commands::CommandError, state::AppState};
use gametunnel_core::config::{load_toml, save_toml};
use tauri::State;

#[derive(Default, serde::Deserialize, serde::Serialize)]
struct Preferences {
    pong: bool,
}

pub(super) fn enabled(state: &AppState) -> Result<bool, CommandError> {
    load_toml::<Preferences>(&state.tunnel()?.dir.path().join("couch.toml"))
        .map(|p| p.pong)
        .map_err(|_| CommandError::failed("Die Einstellung konnte nicht gelesen werden."))
}

#[tauri::command]
pub fn pong_enabled(state: State<'_, AppState>) -> Result<bool, CommandError> {
    enabled(&state)
}

#[tauri::command]
pub fn set_pong_enabled(state: State<'_, AppState>, enabled: bool) -> Result<(), CommandError> {
    save_toml(
        &state.tunnel()?.dir.path().join("couch.toml"),
        &Preferences { pong: enabled },
    )
    .map_err(|_| CommandError::failed("Die Einstellung konnte nicht gespeichert werden."))
}
