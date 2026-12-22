//! Befehle für die Oberfläche. Jeder liefert `Result<T, CommandError>` mit
//! einem deutschen Text, der Problem und Lösung nennt.
//!
//! Alles, was rechnet (Passwort-Ableitung mit Argon2) oder auf das Netz
//! wartet, läuft `async` bzw. in `spawn_blocking`, damit das Fenster nicht hängt.

use std::net::IpAddr;
use std::str::FromStr;

use gametunnel_core::auth::AuthError;
use gametunnel_core::config::{load_toml, save_toml};
use gametunnel_core::detect::detect_servers;
use gametunnel_core::friend::{FriendError, FriendStatus};
use gametunnel_core::host::{HostError, HostStatus};
use gametunnel_core::invite::{invite_link, invite_text, parse_host_id};
use gametunnel_core::profile::{CUSTOM_PROFILE_ID, GameProfile, PortList, builtin_profiles};
use iroh::EndpointId;
use serde::Serialize;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_opener::OpenerExt;
use ts_rs::TS;

use crate::factorio;
use crate::state::AppState;

type CmdResult<T> = Result<T, CommandError>;

/// Art des Fehlers, damit die Oberfläche passend reagiert.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ErrorKind {
    /// Eingabe ungültig, der Nutzer kann sie korrigieren.
    Invalid,
    NotFound,
    /// Etwas ging intern schief (Datei, Netz).
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CommandError {
    pub kind: ErrorKind,
    pub message: String,
}

impl CommandError {
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Invalid, message)
    }

    pub fn failed(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Failed, message)
    }

    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: sentence(&message.into()),
        }
    }
}

/// Großer Anfangsbuchstabe, weil der Kern auch Satzteile liefert.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl From<HostError> for CommandError {
    fn from(e: HostError) -> Self {
        let kind = match &e {
            HostError::Config(_) | HostError::Auth(AuthError::Derivation) => ErrorKind::Failed,
            HostError::UnknownServer => ErrorKind::NotFound,
            HostError::Auth(_)
            | HostError::UnknownProfile(_)
            | HostError::NoPorts
            | HostError::PortInUse { .. }
            | HostError::TooManyServers
            | HostError::InvalidTarget
            | HostError::MissingTarget
            | HostError::InvalidPorts
            | HostError::EmptyName => ErrorKind::Invalid,
        };
        Self::new(kind, e.to_string())
    }
}

impl From<FriendError> for CommandError {
    fn from(e: FriendError) -> Self {
        let kind = match &e {
            FriendError::Config(_) | FriendError::Auth(AuthError::Derivation) => ErrorKind::Failed,
            FriendError::UnknownHost => ErrorKind::NotFound,
            FriendError::Auth(_)
            | FriendError::LoginPending
            | FriendError::TooManyHosts
            | FriendError::OwnId => ErrorKind::Invalid,
        };
        Self::new(kind, e.to_string())
    }
}

fn join_error(e: tauri::Error) -> CommandError {
    CommandError::failed(format!("Interner Fehler: {e}"))
}

pub(crate) fn endpoint_id(text: &str) -> CmdResult<EndpointId> {
    EndpointId::from_str(text.trim()).map_err(|_| CommandError::invalid("Unbekannte ID"))
}

/// Feste Angaben für die Oberfläche.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct AppInfo {
    pub version: String,
    /// Eigene ID, `null` wenn der Start fehlschlug.
    pub id: Option<String>,
    pub invite_link: Option<String>,
    /// Grund, warum GameTunnel nicht läuft.
    pub start_error: Option<String>,
}

#[tauri::command]
pub fn app_info<R: Runtime>(app: AppHandle<R>, state: State<'_, AppState>) -> AppInfo {
    // Erster Aufruf der Oberfläche: zeigt im Protokoll, dass die Seite läuft.
    tracing::debug!("Oberfläche gestartet");
    let id = state.tunnel().ok().map(|t| t.id());
    AppInfo {
        version: app.package_info().version.to_string(),
        id: id.map(|id| id.to_string()),
        invite_link: id.map(|id| invite_link(&id)),
        start_error: state.start_error(),
    }
}

#[tauri::command]
pub fn profiles() -> Vec<GameProfile> {
    builtin_profiles()
}

/// Nur die lokale Anzeige speichern. Versionsangaben gehören zur laufenden Verbindung.
#[derive(Default, serde::Deserialize, Serialize)]
#[serde(default)]
struct DisplayPreferences {
    show_peer_versions: bool,
}

#[tauri::command]
pub fn show_peer_versions(state: State<'_, AppState>) -> CmdResult<bool> {
    load_toml::<DisplayPreferences>(&state.tunnel()?.dir.path().join("display.toml"))
        .map(|prefs| prefs.show_peer_versions)
        .map_err(|_| {
            CommandError::failed("Die Einstellung zur Versionsanzeige konnte nicht gelesen werden.")
        })
}

#[tauri::command]
pub fn set_show_peer_versions(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    save_toml(
        &state.tunnel()?.dir.path().join("display.toml"),
        &DisplayPreferences {
            show_peer_versions: enabled,
        },
    )
    .map_err(|_| {
        CommandError::failed("Die Einstellung zur Versionsanzeige konnte nicht gespeichert werden.")
    })
}

#[tauri::command]
pub fn host_status(state: State<'_, AppState>) -> CmdResult<HostStatus> {
    Ok(state.tunnel()?.host.snapshot())
}

#[tauri::command]
pub fn friend_status(state: State<'_, AppState>) -> CmdResult<FriendStatus> {
    Ok(state.tunnel()?.friend.snapshot())
}

#[tauri::command]
pub async fn factorio_available() -> bool {
    tauri::async_runtime::spawn_blocking(factorio::available)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn start_factorio(
    state: State<'_, AppState>,
    host_id: String,
    server_id: String,
) -> CmdResult<()> {
    let host = endpoint_id(&host_id)?.to_string();
    let friend = state.tunnel()?.friend.clone();
    tauri::async_runtime::spawn_blocking(move || {
        factorio::start(&friend.snapshot(), &host, &server_id)
    })
    .await
    .map_err(join_error)?
}

/// Name für beide Rollen: Freunde sehen ihn beim Host, der Host bei Freunden.
#[tauri::command]
pub async fn set_name(state: State<'_, AppState>, name: String) -> CmdResult<()> {
    let tunnel = state.tunnel()?;
    tunnel.host.set_name(&name)?;
    tunnel.friend.set_name(&name)?;
    Ok(())
}

#[tauri::command]
pub async fn host_set_enabled(state: State<'_, AppState>, enabled: bool) -> CmdResult<()> {
    Ok(state.tunnel()?.host.set_enabled(enabled)?)
}

#[tauri::command]
pub async fn host_set_password(state: State<'_, AppState>, password: String) -> CmdResult<()> {
    let password = zeroize::Zeroizing::new(password);
    let host = state.tunnel()?.host.clone();
    tauri::async_runtime::spawn_blocking(move || host.set_password(&password))
        .await
        .map_err(join_error)??;
    Ok(())
}

/// `None` oder leer: die LAN-Adresse dieses PCs.
#[tauri::command]
pub async fn host_set_target_ip(state: State<'_, AppState>, ip: Option<String>) -> CmdResult<()> {
    let ip = match ip.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        None => None,
        Some(text) => Some(IpAddr::from_str(text).map_err(|_| {
            CommandError::invalid(format!(
                "„{text}“ ist keine IP-Adresse. Beispiel: 192.168.178.50"
            ))
        })?),
    };
    Ok(state.tunnel()?.host.set_target_ip(ip)?)
}

/// `ports` nur für eigene Server, z. B. `tcp:25565, udp:2456-2457`.
#[tauri::command]
pub async fn host_add_server(
    state: State<'_, AppState>,
    profile_id: String,
    name: Option<String>,
    ports: Option<String>,
) -> CmdResult<()> {
    let ports = match ports.as_deref().map(str::trim) {
        Some(text) if profile_id == CUSTOM_PROFILE_ID && !text.is_empty() => {
            PortList::from_str(text)
                .map_err(|e| CommandError::invalid(e.to_string()))?
                .0
        }
        _ => Vec::new(),
    };
    state
        .tunnel()?
        .host
        .add_server(name.as_deref(), &profile_id, ports)?;
    Ok(())
}

#[tauri::command]
pub async fn host_remove_server(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    Ok(state.tunnel()?.host.remove_server(&id)?)
}

#[tauri::command]
pub async fn host_remove_friend(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let id = endpoint_id(&id)?;
    let tunnel = state.tunnel()?;
    tunnel.host.remove_friend(&id)?;
    crate::chat::forget_if_removed(tunnel, id).await
}

/// Profile, deren Server gerade laufen und die noch nicht eingetragen sind.
#[tauri::command]
pub async fn host_detect_servers(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    let status = state.tunnel()?.host.snapshot();
    let Some(target) = status.target_ip.as_deref().and_then(|t| t.parse().ok()) else {
        return Ok(Vec::new());
    };
    let found = detect_servers(&builtin_profiles(), target).await;
    Ok(found
        .into_iter()
        .filter(|id| !status.servers.iter().any(|s| &s.profile_id == id))
        .collect())
}

/// Kopiert den Einladungstext mit Link und ID.
#[tauri::command]
pub async fn copy_invite<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    let tunnel = state.tunnel()?;
    let text = invite_text(&tunnel.host.snapshot().name, &tunnel.id());
    copy(&app, text)
}

#[tauri::command]
pub async fn copy_text<R: Runtime>(app: AppHandle<R>, text: String) -> CmdResult<()> {
    copy(&app, text)
}

fn copy<R: Runtime>(app: &AppHandle<R>, text: String) -> CmdResult<()> {
    app.clipboard()
        .write_text(text)
        .map_err(|e| CommandError::failed(format!("Kopieren hat nicht geklappt: {e}")))
}

/// Fügt einen Host hinzu oder gibt ein neues Passwort weiter. `text` darf die
/// ID, der Link oder der ganze Einladungstext sein. Liefert die Host-ID.
#[tauri::command]
pub async fn friend_add_host(
    state: State<'_, AppState>,
    text: String,
    password: Option<String>,
) -> CmdResult<String> {
    let password = password
        .map(zeroize::Zeroizing::new)
        .filter(|p| !p.trim().is_empty());
    let id = parse_host_id(&text).ok_or_else(|| {
        CommandError::invalid(
            "Keine gültige ID gefunden. Füge die ID oder den Einladungslink des Hosts ein.",
        )
    })?;
    let friend = state.tunnel()?.friend.clone();
    tauri::async_runtime::spawn_blocking(move || {
        friend.add_host(id, password.as_deref().map(String::as_str))
    })
    .await
    .map_err(join_error)??;
    Ok(id.to_string())
}

#[tauri::command]
pub async fn friend_remove_host(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let id = endpoint_id(&id)?;
    let tunnel = state.tunnel()?;
    tunnel.friend.remove_host(&id)?;
    crate::chat::forget_if_removed(tunnel, id).await
}

/// Holt die Host-ID aus dem zuletzt geöffneten Einladungslink ab.
#[tauri::command]
pub fn take_invite(state: State<'_, AppState>) -> Option<String> {
    state.take_invite()
}

/// Öffnet den Ordner mit `relays.toml` und den übrigen Einstellungen.
#[tauri::command]
pub async fn open_config_dir<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> CmdResult<()> {
    let dir = state.tunnel()?.dir.path().to_owned();
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| CommandError::failed(format!("Ordner lässt sich nicht öffnen: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_start_with_capital_letter() {
        let e: CommandError = HostError::TooManyServers.into();
        assert_eq!(e.kind, ErrorKind::Invalid);
        assert!(e.message.starts_with('H'), "{}", e.message);
    }

    #[test]
    fn unknown_server_is_not_found() {
        let e: CommandError = HostError::UnknownServer.into();
        assert_eq!(e.kind, ErrorKind::NotFound);
    }

    #[test]
    fn own_id_is_invalid_input() {
        let e: CommandError = FriendError::OwnId.into();
        assert_eq!(e.kind, ErrorKind::Invalid);
        assert_eq!(e.message, "Das ist die eigene ID");
    }

    #[test]
    fn errors_serialize_for_the_frontend() {
        let json = serde_json::to_string(&CommandError::invalid("x")).unwrap();
        assert_eq!(json, r#"{"kind":"invalid","message":"X"}"#);
    }
}
