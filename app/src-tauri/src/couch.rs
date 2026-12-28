//! Nur der Host darf aus der aktuellen, lokal erzeugten Fensterauswahl wählen.
//! Keine Pfade, Tastatureingaben oder URLs aus dem Webview übernehmen.
pub mod driver;
pub mod pong;
pub mod split;

use crate::{commands::CommandError, state::AppState};
use gametunnel_core::couch::{CouchMode, Session, StreamFps, StreamResolution};
use gametunnel_core::host::StreamSettings;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_opener::OpenerExt;

#[derive(serde::Serialize, ts_rs::TS)]
#[ts(export)]
pub struct CouchOptions {
    supported: bool,
    driver: bool,
    restart_required: bool,
    minimized: Vec<String>,
    windows: Vec<(String, String)>,
}

#[cfg(any(windows, test))]
impl CouchOptions {
    fn for_windows(driver: bool, restart_required: bool, picks: Vec<(u64, String, bool)>) -> Self {
        let mut minimized = Vec::new();
        let windows = picks
            .into_iter()
            .map(|(id, title, iconic)| {
                let id = id.to_string();
                if iconic {
                    minimized.push(id.clone());
                }
                (id, title)
            })
            .collect();
        Self {
            supported: cfg!(target_arch = "x86_64"),
            driver,
            restart_required,
            minimized,
            windows,
        }
    }
}

#[tauri::command]
pub async fn couch_options() -> Result<CouchOptions, CommandError> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(|| {
            use gametunnel_controller_test as adapter;
            let status =
                adapter::driver_status().map_err(|e| CommandError::failed(e.to_string()))?;
            let driver = matches!(status, adapter::DriverStatus::Ready);
            let windows = if driver {
                adapter::windows().map_err(|e| CommandError::failed(e.to_string()))?
            } else {
                Vec::new()
            };
            Ok(CouchOptions::for_windows(
                driver,
                matches!(status, adapter::DriverStatus::Restart),
                windows,
            ))
        })
        .await
        .map_err(|_| CommandError::failed("Die Spielfenster konnten nicht ermittelt werden"))?
    }
    #[cfg(not(windows))]
    Ok(CouchOptions {
        supported: false,
        driver: false,
        restart_required: false,
        minimized: Vec::new(),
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

#[cfg(windows)]
fn stream_output(session: &Session, share_audio: bool) -> gametunnel_controller_test::StreamOutput {
    let playback = session.clone();
    let timing = session.clone();
    let quality = session.clone();
    let video = session.clone();
    let load = session.clone();
    let sound = session.clone();
    let mut output = gametunnel_controller_test::StreamOutput {
        full_window: session.full_window_slots(),
        generation: std::sync::Arc::new(move || playback.stream_generation()),
        frame_interval: Box::new(move || timing.capture_interval()),
        height: Box::new(move |slot| quality.capture_height(slot)),
        frame: Box::new(move |slot, jpeg| match video.mode() {
            CouchMode::Split => video.slot_frame(slot, jpeg),
            CouchMode::Window => video.frame(jpeg),
            CouchMode::Pong => {}
        }),
        timing: Box::new(move |timing| {
            let ms = |time: std::time::Duration| (time.as_micros() + 500) as u32 / 1000;
            load.set_capture_timing(gametunnel_core::couch::CaptureTiming {
                fps: timing.fps,
                copy: ms(timing.copy),
                encode: ms(timing.encode),
            });
        }),
        sound: None,
    };
    if share_audio {
        output.sound = Some(Box::new(move |samples| sound.audio(samples)));
    }
    output
}

#[tauri::command]
pub fn couch_start(
    state: State<'_, AppState>,
    window_id: Option<String>,
    audio: Option<bool>,
    resolution: Option<StreamResolution>,
    fps: Option<StreamFps>,
) -> Result<(), CommandError> {
    let host = &state.tunnel()?.host;
    let Some(window_id) = window_id else {
        if !pong::enabled(&state)? {
            return Err(CommandError::invalid("Pong ist deaktiviert."));
        }
        let session = Session::new(CouchMode::Pong);
        session.set_fps(match fps {
            Some(fps) => fps,
            None => host.stream_settings()?.fps,
        });
        return Ok(host.add_couch(session)?);
    };
    #[cfg(windows)]
    {
        let id = window_id
            .parse()
            .map_err(|_| CommandError::invalid("Bitte das Spiel noch einmal auswählen"))?;
        let session = Session::new(CouchMode::Window);
        let settings = host.stream_settings()?;
        session.set_quality(
            resolution.unwrap_or(settings.resolution),
            fps.unwrap_or(settings.fps),
        );
        session.set_status("Spiel wird vorbereitet …".into());
        host.add_couch(session.clone())?;
        std::thread::spawn(move || {
            let input = session.clone();
            let output = stream_output(&session, audio.unwrap_or_default());
            let status = session.clone();
            let result = gametunnel_controller_test::run_window(
                id,
                move || input.input(),
                output,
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
        let _ = (window_id, audio, resolution);
        Err(CommandError::invalid(
            "Spielfenster werden auf Windows 11 x64 unterstützt",
        ))
    }
}

#[tauri::command]
pub fn stream_settings(state: State<'_, AppState>) -> Result<StreamSettings, CommandError> {
    Ok(state.tunnel()?.host.stream_settings()?)
}

#[tauri::command]
pub fn couch_quality(
    state: State<'_, AppState>,
    game_id: Option<String>,
    resolution: StreamResolution,
    fps: StreamFps,
) -> Result<(), CommandError> {
    Ok(state
        .tunnel()?
        .host
        .set_couch_quality(game_id.as_deref(), StreamSettings { resolution, fps })?)
}

#[tauri::command]
pub fn couch_pause(
    state: State<'_, AppState>,
    game_id: String,
    paused: bool,
) -> Result<(), CommandError> {
    Ok(state.tunnel()?.host.set_couch_paused(&game_id, paused)?)
}

#[tauri::command]
pub fn couch_status(state: State<'_, AppState>, game_id: String) -> Result<String, CommandError> {
    Ok(state.tunnel()?.host.couch_status(&game_id)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimized_games_keep_their_opaque_ids_and_titles() {
        let state = CouchOptions::for_windows(
            true,
            false,
            vec![
                (3, "Spiel".into(), false),
                (u64::MAX, "Rennen".into(), true),
            ],
        );
        assert_eq!(state.windows[0], ("3".into(), "Spiel".into()));
        assert_eq!(state.windows[1], (u64::MAX.to_string(), "Rennen".into()));
        assert_eq!(state.minimized, [u64::MAX.to_string()]);
    }
}
