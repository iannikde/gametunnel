//! Nur der Host darf aus der aktuellen, lokal erzeugten Fensterauswahl wählen.
//! Keine Pfade, Tastatureingaben oder URLs aus dem Webview übernehmen.
pub mod split;

use crate::{commands::CommandError, state::AppState};
use gametunnel_core::couch::{CouchMode, Session};
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_opener::OpenerExt;

#[derive(serde::Serialize, ts_rs::TS)]
#[ts(export)]
pub struct CouchOptions {
    supported: bool,
    driver: bool,
    windows: Vec<(String, String)>,
}

#[tauri::command]
pub async fn couch_options() -> Result<CouchOptions, CommandError> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(|| {
            use gametunnel_controller_test as adapter;
            let driver =
                adapter::driver_present().map_err(|e| CommandError::failed(e.to_string()))?;
            let windows = if driver {
                adapter::windows()
                    .map_err(|e| CommandError::failed(e.to_string()))?
                    .into_iter()
                    .map(|(id, label)| (id.to_string(), label))
                    .collect()
            } else {
                Vec::new()
            };
            Ok(CouchOptions {
                supported: cfg!(target_arch = "x86_64"),
                driver,
                windows,
            })
        })
        .await
        .map_err(|_| CommandError::failed("Die Spielfenster konnten nicht ermittelt werden"))?
    }
    #[cfg(not(windows))]
    Ok(CouchOptions {
        supported: false,
        driver: false,
        windows: Vec::new(),
    })
}

#[tauri::command]
pub fn couch_driver<R: Runtime>(app: AppHandle<R>) -> Result<(), CommandError> {
    app.opener()
        .open_url(
            "https://github.com/vadimgrn/usbip-win2/releases/tag/v.0.9.8.1",
            None::<&str>,
        )
        .map_err(|_| CommandError::failed("Die Treiberseite konnte nicht geöffnet werden"))
}

#[tauri::command]
pub fn couch_start(
    state: State<'_, AppState>,
    window_id: Option<String>,
) -> Result<(), CommandError> {
    let host = &state.tunnel()?.host;
    let Some(window_id) = window_id else {
        return Ok(host.add_couch(Session::new(CouchMode::Pong))?);
    };
    #[cfg(windows)]
    {
        let id = window_id
            .parse()
            .map_err(|_| CommandError::invalid("Bitte das Spiel noch einmal auswählen"))?;
        let session = Session::new(CouchMode::Window);
        session.set_status("Spiel wird vorbereitet …".into());
        host.add_couch(session.clone())?;
        std::thread::spawn(move || {
            let input = session.clone();
            let video = session.clone();
            let status = session.clone();
            let result = gametunnel_controller_test::run_window(
                id,
                move || input.input(),
                move |jpeg| video.frame(jpeg),
                move |text| status.set_status(text),
            );
            session.stop();
            session.set_status(match result {
                Ok(()) => "Spiel geschlossen. Klicke auf „Beenden“.".to_owned(),
                Err(error) => format!("{error} Klicke auf „Beenden“ und wähle das Spiel erneut."),
            });
        });
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = window_id;
        Err(CommandError::invalid(
            "Spielfenster werden auf Windows 11 x64 unterstützt",
        ))
    }
}

#[tauri::command]
pub fn couch_status(state: State<'_, AppState>, game_id: String) -> Result<String, CommandError> {
    Ok(state.tunnel()?.host.couch_status(&game_id)?)
}
