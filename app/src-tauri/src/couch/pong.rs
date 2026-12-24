//! Die optionalen Couch-Koop-Schalter teilen sich die lokale Konfiguration.
use crate::{commands::CommandError, state::AppState};
use gametunnel_core::config::{load_toml, save_toml};
use tauri::State;

#[derive(Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
struct Preferences {
    pong: bool,
    self_invite: bool,
}

impl Preferences {
    fn read(state: &AppState) -> Result<Self, CommandError> {
        load_toml(&state.tunnel()?.dir.path().join("couch.toml"))
            .map_err(|_| CommandError::failed("Die Einstellung konnte nicht gelesen werden."))
    }

    fn save(&self, state: &AppState) -> Result<(), CommandError> {
        save_toml(&state.tunnel()?.dir.path().join("couch.toml"), self)
            .map_err(|_| CommandError::failed("Die Einstellung konnte nicht gespeichert werden."))
    }
}

pub(super) fn enabled(state: &AppState) -> Result<bool, CommandError> {
    Ok(Preferences::read(state)?.pong)
}

#[tauri::command]
pub fn pong_enabled(state: State<'_, AppState>) -> Result<bool, CommandError> {
    enabled(&state)
}

#[tauri::command]
pub fn set_pong_enabled(state: State<'_, AppState>, enabled: bool) -> Result<(), CommandError> {
    let _guard = state
        .couch_preferences
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut prefs = Preferences::read(&state)?;
    prefs.pong = enabled;
    prefs.save(&state)
}

fn self_guest(state: &AppState, change: Option<bool>) -> Result<Option<String>, CommandError> {
    let _guard = state
        .couch_preferences
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut prefs = Preferences::read(state)?;
    if let Some(enabled) = change {
        prefs.self_invite = enabled;
        prefs.save(state)?;
    }
    Ok(state
        .tunnel()?
        .host
        .set_self_invite_enabled(prefs.self_invite)
        .map(|id| id.to_string()))
}

#[tauri::command]
pub fn self_invite_id(state: State<'_, AppState>) -> Result<Option<String>, CommandError> {
    self_guest(&state, None)
}

#[tauri::command]
pub fn set_self_invite_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<Option<String>, CommandError> {
    self_guest(&state, Some(enabled))
}
