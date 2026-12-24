//! GameTunnel als Desktop-App: ein Fenster mit „Hosten“ und „Mitspielen“,
//! ein Symbol im Infobereich und Einladungslinks (`gametunnel://join/<ID>`).
//!
//! Die Logik steckt im Kern (`gametunnel-core`). Hier wird sie gestartet, an
//! die Oberfläche angebunden (Befehle und Ereignisse) und beim Beenden sauber
//! heruntergefahren, damit Freunde sofort „offline“ sehen.

mod chat;
mod commands;
mod couch;
mod factorio;
mod relay;
mod state;
mod tray;
mod updates;
mod web;
mod web_identity;

use std::sync::Arc;
use std::time::Duration;

use gametunnel_core::app::GameTunnel;
use gametunnel_core::config::ConfigDir;
use gametunnel_core::invite::parse_host_id;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Runtime, WindowEvent};
use tauri_plugin_deep_link::DeepLinkExt;
use tracing::warn;

use crate::state::AppState;

const MAIN_WINDOW: &str = "main";
/// So lange darf das Abmelden bei Freunden und Hosts beim Beenden dauern.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// Ereignisnamen, auf die die Oberfläche hört.
mod events {
    pub const HOST_STATUS: &str = "host-status";
    pub const FRIEND_STATUS: &str = "friend-status";
    pub const INVITE: &str = "invite";
    pub const UPDATE_PROGRESS: &str = "update-progress";
}

pub fn run() {
    #[cfg(windows)]
    if let Some(code) = couch::driver::installer(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    init_logging();
    let app = tauri::Builder::default()
        // Muss als erstes Plugin stehen: Ein zweiter Start zeigt nur das Fenster.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main(app);
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            setup(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // Schließen schickt die App in den Infobereich, sie läuft weiter.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(invoke_handler())
        .build(tauri::generate_context!())
        .expect("GameTunnel konnte nicht starten");

    app.run(|app, event| match event {
        // Auch Beenden über das System (macOS: Cmd+Q) meldet erst ab. Nur beim
        // ersten Mal: Das zweite ExitRequested kommt vom eigenen `exit` danach.
        RunEvent::ExitRequested { api, .. } if app.state::<AppState>().begin_quit() => {
            api.prevent_exit();
            shutdown_and_exit(app.clone());
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show_main(app),
        _ => {}
    });
}

/// Alle Befehle der Oberfläche. Eigene Funktion, damit Tests dieselbe Liste nutzen.
fn invoke_handler<R: Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::app_info,
        commands::show_peer_versions,
        commands::set_show_peer_versions,
        relay::relay_status,
        relay::relay_connect,
        relay::relay_disconnect,
        updates::updates_enabled,
        updates::experimental_updates,
        updates::set_experimental_updates,
        updates::check_update,
        updates::install_update,
        commands::profiles,
        commands::host_status,
        commands::friend_status,
        chat::chat_status,
        chat::chat_send,
        chat::chat_delete,
        chat::chat_clear,
        commands::factorio_available,
        commands::start_factorio,
        commands::set_name,
        commands::host_set_enabled,
        commands::host_set_password,
        commands::host_set_target_ip,
        commands::host_add_server,
        commands::host_remove_server,
        commands::host_remove_friend,
        commands::host_detect_servers,
        commands::copy_invite,
        commands::copy_text,
        commands::friend_add_host,
        commands::friend_remove_host,
        commands::take_invite,
        commands::open_config_dir,
        web::web_detect,
        couch::pong::pong_enabled,
        couch::pong::set_pong_enabled,
        couch::pong::self_invite_id,
        couch::pong::set_self_invite_enabled,
        couch::couch_options,
        couch::couch_driver,
        couch::driver::couch_install_driver,
        couch::couch_start,
        couch::split::couch_preview,
        couch::split::couch_split,
        couch::couch_status,
        couch::stream_settings,
        couch::couch_quality,
        couch::couch_pause,
        web::web_share,
        web::web_stop,
        web::web_invite,
        web::web_https_status,
        web::web_https_install,
        web::web_https_remove,
        web::web_open,
        web::web_open_local,
        web::web_open_self,
    ]
}

fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    updates::setup(app)?;
    let started = match config_dir() {
        Ok(dir) => tauri::async_runtime::block_on(GameTunnel::start_desktop(dir))
            .map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    if let Err(reason) = &started {
        warn!("GameTunnel startet nicht: {reason}");
    }
    app.manage(AppState::new(started));
    tray::create(app, show_main, quit)?;
    if let Ok(tunnel) = app.state::<AppState>().tunnel() {
        chat::forward_changes(app, &tunnel.chat);
        forward_status(app, Arc::clone(tunnel));
    }
    setup_invites(app);
    Ok(())
}

/// Konfigurationsordner. `GAMETUNNEL_CONFIG_DIR` setzt einen anderen, etwa zum
/// Testen oder für eine zweite Identität auf demselben PC.
fn config_dir() -> Result<ConfigDir, gametunnel_core::config::ConfigError> {
    match std::env::var_os("GAMETUNNEL_CONFIG_DIR") {
        Some(dir) => Ok(ConfigDir::new(dir)),
        None => ConfigDir::default_location(),
    }
}

/// Einladungslinks: beim Start mitgegeben oder später geöffnet.
fn setup_invites(app: &AppHandle) {
    // Unter Windows registriert die App das Schema selbst für den Nutzer
    // (HKCU), auch ohne Installer, z. B. beim Entwickeln.
    #[cfg(windows)]
    if let Err(e) = app.deep_link().register_all() {
        warn!("Einladungslinks nicht registriert: {e}");
    }
    if let Ok(Some(urls)) = app.deep_link().get_current() {
        for url in urls {
            receive_invite(app, url.as_str());
        }
    }
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| {
        for url in event.urls() {
            receive_invite(&handle, url.as_str());
        }
        show_main(&handle);
    });
}

fn receive_invite(app: &AppHandle, url: &str) {
    if let Some(id) = parse_host_id(url) {
        app.state::<AppState>().set_invite(id.to_string());
        let _ = app.emit(events::INVITE, ());
    }
}

/// Reicht Zustandsänderungen an Oberfläche und Infobereich weiter.
fn forward_status(app: &AppHandle, tunnel: Arc<GameTunnel>) {
    let mut host_rx = tunnel.host.status();
    let mut friend_rx = tunnel.friend.status();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut notifications = web::Notifications::default();
        loop {
            let host = host_rx.borrow_and_update().clone();
            let friend = friend_rx.borrow_and_update().clone();
            tray::update(&app, &host, &friend);
            let _ = app.emit(events::HOST_STATUS, &host);
            let _ = app.emit(events::FRIEND_STATUS, &friend);
            if notifications.received(&friend) {
                web::notify(&app);
            }
            tokio::select! {
                changed = host_rx.changed() => if changed.is_err() { break },
                changed = friend_rx.changed() => if changed.is_err() { break },
            }
        }
    });
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// „Beenden“ im Infobereich.
fn quit(app: &AppHandle) {
    if app.state::<AppState>().begin_quit() {
        shutdown_and_exit(app.clone());
    }
}

fn shutdown_and_exit(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        shutdown_tunnel(&app).await;
        app.exit(0);
    });
}

async fn shutdown_tunnel<R: Runtime>(app: &AppHandle<R>) {
    if let Ok(tunnel) = app.state::<AppState>().tunnel()
        && tokio::time::timeout(SHUTDOWN_TIMEOUT, tunnel.shutdown())
            .await
            .is_err()
    {
        warn!("Abmelden dauerte zu lange, beende trotzdem");
    }
}

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,iroh=warn,noq=warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

#[cfg(test)]
mod ipc_tests;
