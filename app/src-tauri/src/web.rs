//! Browser-Spiele. Nur ein Klick des Gasts öffnet eine von GameTunnel selbst
//! erzeugte HTTPS-Adresse. Hosts und Webview können keine URL vorgeben.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::{Duration, Instant},
};

use gametunnel_core::{
    browser_proxy::{self, BrowserAccess, BrowserSession},
    friend::FriendStatus,
    web::WebError,
};
use iroh::EndpointId;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_opener::OpenerExt;

use crate::{
    commands::{CommandError, endpoint_id},
    state::AppState,
    web_identity,
};

pub type Sessions = HashMap<(EndpointId, String), BrowserSession>;
type CmdResult<T> = Result<T, CommandError>;

impl From<WebError> for CommandError {
    fn from(error: WebError) -> Self {
        match error {
            WebError::Randomness | WebError::ReadSettings | WebError::SaveSettings => {
                Self::failed(error.to_string())
            }
            _ => Self::invalid(error.to_string()),
        }
    }
}

#[tauri::command]
pub async fn web_detect(state: State<'_, AppState>) -> CmdResult<Vec<u16>> {
    state.tunnel()?;
    Ok(browser_proxy::detect().await)
}

#[tauri::command]
pub async fn web_share(state: State<'_, AppState>, name: String, address: String) -> CmdResult<()> {
    let tunnel = state.tunnel()?;
    let target = browser_proxy::resolve(&address)
        .await
        .map_err(CommandError::invalid)?;
    Ok(tunnel.host.add_web_game(&name, target)?)
}

#[tauri::command]
pub fn web_stop(state: State<'_, AppState>, game_id: String) -> CmdResult<()> {
    Ok(state.tunnel()?.host.remove_web_game(&game_id)?)
}

#[tauri::command]
pub fn web_invite(state: State<'_, AppState>, friend_id: String, game_id: String) -> CmdResult<()> {
    Ok(state
        .tunnel()?
        .host
        .invite_web_game(&endpoint_id(&friend_id)?, &game_id)?)
}

async fn identity<T: Send + 'static>(
    state: &AppState,
    action: fn(&Path) -> Result<T, String>,
) -> CmdResult<T> {
    let dir = state.tunnel()?.dir.path().to_owned();
    tauri::async_runtime::spawn_blocking(move || action(&dir))
        .await
        .map_err(|_| CommandError::failed("Lokales HTTPS konnte nicht eingerichtet werden"))?
        .map_err(CommandError::failed)
}

#[tauri::command]
pub async fn web_https_status(state: State<'_, AppState>) -> CmdResult<web_identity::HttpsStatus> {
    let _guard = state.browsers.lock().await;
    identity(&state, web_identity::status).await
}

#[tauri::command]
pub async fn web_https_install(state: State<'_, AppState>) -> CmdResult<()> {
    let mut sessions = state.browsers.lock().await;
    identity(&state, web_identity::install).await?;
    sessions.clear();
    Ok(())
}

#[tauri::command]
pub async fn web_https_remove(state: State<'_, AppState>) -> CmdResult<()> {
    let mut sessions = state.browsers.lock().await;
    sessions.clear();
    identity(&state, web_identity::remove).await
}

#[tauri::command]
pub async fn web_open<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    host_id: String,
    invite_id: String,
) -> CmdResult<()> {
    let host = endpoint_id(&host_id)?;
    let access = state.tunnel()?.friend.web_access(&host, &invite_id)?;
    open(
        app,
        &state,
        (host, invite_id),
        BrowserAccess::Invited(access),
    )
    .await
}

#[tauri::command]
pub async fn web_open_self<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game_id: String,
    friend_id: String,
) -> CmdResult<()> {
    let guest = endpoint_id(&friend_id)?;
    let access = state
        .tunnel()?
        .host
        .open_self_test(&guest, &game_id)
        .await?;
    open(
        app,
        &state,
        (guest, game_id),
        BrowserAccess::Invited(access),
    )
    .await
}

#[tauri::command]
pub async fn web_open_local<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    game_id: String,
) -> CmdResult<()> {
    let tunnel = state.tunnel()?;
    let access = tunnel.host.local_web_game(&game_id)?;
    open(
        app,
        &state,
        (tunnel.id(), game_id),
        BrowserAccess::Local(access),
    )
    .await
}

async fn open<R: Runtime>(
    app: AppHandle<R>,
    state: &AppState,
    key: (EndpointId, String),
    access: BrowserAccess,
) -> CmdResult<()> {
    let mut sessions = state.browsers.lock().await;
    sessions.retain(|_, session| session.url().is_some());
    let identity = identity(state, web_identity::load).await?;
    let (session, created) = match sessions.entry(key.clone()) {
        std::collections::hash_map::Entry::Occupied(entry) => (entry.into_mut(), false),
        std::collections::hash_map::Entry::Vacant(entry) => {
            let session = BrowserSession::start(access, &identity.suffix, identity.tls)
                .await
                .map_err(|_| CommandError::failed("Lokales HTTPS konnte nicht starten"))?;
            (entry.insert(session), true)
        }
    };
    let url = session.url().ok_or(WebError::Expired)?;
    if app.opener().open_url(url, None::<&str>).is_err() {
        // Einen fehlgeschlagenen Testaufbau freigeben, offene Tabs beibehalten.
        if created {
            sessions.remove(&key);
        }
        return Err(CommandError::failed(
            "Der Standardbrowser konnte nicht geöffnet werden",
        ));
    }
    Ok(())
}

#[derive(Default)]
pub struct Notifications {
    seen: HashSet<(String, String)>,
    last_sound: Option<Instant>,
}

impl Notifications {
    pub fn received(&mut self, status: &FriendStatus) -> bool {
        let current: HashSet<_> = status
            .hosts
            .iter()
            .flat_map(|host| {
                host.web_invites
                    .iter()
                    .map(|invite| (host.id.clone(), invite.id.clone()))
            })
            .collect();
        let new = !current.is_subset(&self.seen);
        self.seen = current;
        if !new
            || self
                .last_sound
                .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            return false;
        }
        self.last_sound = Some(Instant::now());
        true
    }
}

pub fn notify(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(crate::MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            System::Diagnostics::Debug::MessageBeep, UI::WindowsAndMessaging::MB_ICONINFORMATION,
        };
        // SAFETY: Asynchroner Systemklang ohne Zeiger oder geteilten Zustand.
        unsafe {
            MessageBeep(MB_ICONINFORMATION);
        }
    }
    #[cfg(target_os = "macos")]
    tauri::async_runtime::spawn_blocking(|| {
        let _ = std::process::Command::new("/usr/bin/afplay")
            .arg("/System/Library/Sounds/Pop.aiff")
            .status();
    });
}

#[cfg(test)]
mod tests;
