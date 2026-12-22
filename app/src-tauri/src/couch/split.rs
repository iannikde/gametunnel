//! Der Host sieht die Vorschau lokal. Für jeden Gast gibt es nur seinen
//! vorab gewählten Bildausschnitt oder das ganze Spiel und eine eigene Steuerung.
#[cfg(windows)]
mod host_view;

use crate::commands::{CommandError, endpoint_id};
use crate::state::AppState;
use iroh::EndpointId;
use tauri::State;

#[derive(serde::Serialize, ts_rs::TS)]
#[ts(export)]
pub struct CouchPreview {
    image: String,
    width: u32,
    height: u32,
}

#[derive(serde::Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SplitLayout {
    width: u32,
    height: u32,
    // x, y, Breite, Höhe in Originalpixeln. Der erste Bereich bleibt lokal.
    regions: Vec<[u16; 4]>,
    guests: Vec<String>,
    #[ts(optional)]
    full_guests: Option<Vec<String>>,
    host_view: bool,
}

impl SplitLayout {
    fn validate(&self) -> Result<Vec<EndpointId>, CommandError> {
        if !(1..=3).contains(&self.guests.len()) || self.regions.len() != self.guests.len() + 1 {
            return Err(CommandError::invalid(
                "Wähle für jeden Gast genau einen Platz.",
            ));
        }
        if self.width > 8192 || self.height > 8192 || self.width * self.height > 12_000_000 {
            return Err(CommandError::invalid(
                "Verkleinere das Spielfenster und erstelle eine neue Vorschau.",
            ));
        }
        for (index, rect) in self.regions.iter().enumerate() {
            let [x, y, w, h] = rect.map(u32::from);
            if w < 32 || h < 32 || x + w > self.width || y + h > self.height {
                return Err(CommandError::invalid(
                    "Wähle mindestens 32 × 32 Pixel innerhalb des Spielbilds.",
                ));
            }
            if self.regions[..index].iter().any(|other| {
                let [a, b, c, d] = other.map(u32::from);
                x < a + c && a < x + w && y < b + d && b < y + h
            }) {
                return Err(CommandError::invalid(
                    "Die Bildausschnitte dürfen sich nicht überlappen.",
                ));
            }
        }
        let mut ids = Vec::new();
        for guest in &self.guests {
            let id = endpoint_id(guest)?;
            if ids.contains(&id) {
                return Err(CommandError::invalid(
                    "Jeder Freund kann nur einen Platz belegen.",
                ));
            }
            ids.push(id);
        }
        let full = self.full_guests.as_deref().unwrap_or_default();
        if full.len() > self.guests.len()
            || full
                .iter()
                .enumerate()
                .any(|(i, id)| !self.guests.contains(id) || full[..i].contains(id))
        {
            return Err(CommandError::invalid(
                "Prüfe, wer das ganze Spielbild sehen darf.",
            ));
        }
        Ok(ids)
    }
}

fn selection(window_id: &str) -> Result<u64, CommandError> {
    window_id
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)
        .ok_or_else(|| CommandError::invalid("Wähle das Spielfenster erneut aus."))
}

/// Zentriert den lokalen Platz mit unverändertem Seitenverhältnis auf dem Monitor.
#[cfg(any(windows, test))]
fn fit(width: i32, height: i32, monitor_w: i32, monitor_h: i32) -> [i32; 4] {
    let scale =
        (f64::from(monitor_w) / f64::from(width)).min(f64::from(monitor_h) / f64::from(height));
    let w = ((scale * f64::from(width)).round() as i32).clamp(1, monitor_w);
    let h = ((scale * f64::from(height)).round() as i32).clamp(1, monitor_h);
    [(monitor_w - w) / 2, (monitor_h - h) / 2, w, h]
}

#[cfg(windows)]
fn busy() -> CommandError {
    CommandError::failed("Warte, bis die Vorschau fertig ist.")
}

#[tauri::command]
pub async fn couch_preview(
    state: State<'_, AppState>,
    window_id: String,
) -> Result<CouchPreview, CommandError> {
    let id = selection(&window_id)?;
    #[cfg(windows)]
    {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let mut last = state.split_preview.try_lock().map_err(|_| busy())?;
        *last = None;
        let (bytes, width, height) = tauri::async_runtime::spawn_blocking(move || {
            gametunnel_controller_test::preview_window(id)
        })
        .await
        .map_err(|_| CommandError::failed("Die Vorschau wurde unterbrochen."))?
        .map_err(|e| CommandError::failed(e.to_string()))?;
        *last = Some((id, width, height));
        Ok(CouchPreview {
            image: format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)),
            width,
            height,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (state, id);
        Err(CommandError::invalid(
            "Split-Screen benötigt Windows 11 x64.",
        ))
    }
}

#[tauri::command]
pub async fn couch_split(
    state: State<'_, AppState>,
    window_id: String,
    layout: SplitLayout,
    audio: Option<bool>,
    resolution: Option<gametunnel_core::couch::StreamResolution>,
) -> Result<(), CommandError> {
    let id = selection(&window_id)?;
    let guests = layout.validate()?;
    #[cfg(windows)]
    {
        let mut last = state.split_preview.try_lock().map_err(|_| busy())?;
        if *last != Some((id, layout.width, layout.height)) {
            return Err(CommandError::invalid(
                "Erstelle zuerst eine Vorschau des gewählten Spielfensters.",
            ));
        }
        let handle = gametunnel_controller_test::selected_handle(id)
            .map_err(|e| CommandError::failed(e.to_string()))?;
        let full = layout
            .full_guests
            .iter()
            .flatten()
            .map(|id| endpoint_id(id))
            .collect::<Result<Vec<_>, _>>()?;
        let room = gametunnel_core::couch::Session::split_with_views(guests, full)?;
        room.set_resolution(resolution.unwrap_or_default());
        room.set_status("Spielerplätze werden vorbereitet …".into());
        state.tunnel()?.host.add_split(room.clone())?;
        *last = None;
        std::thread::spawn(move || {
            let outcome = run(id, handle, layout, &room, audio.unwrap_or_default());
            room.stop();
            room.set_status(match outcome {
                Ok(()) => "Spiel geschlossen. Klicke auf „Beenden“.".to_owned(),
                Err(reason) => {
                    format!("{reason} Klicke auf „Beenden“ und richte die Aufteilung erneut ein.")
                }
            });
        });
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (id, guests, state, layout.host_view, audio, resolution);
        Err(CommandError::invalid(
            "Split-Screen benötigt Windows 11 x64.",
        ))
    }
}

#[cfg(windows)]
fn run(
    id: u64,
    handle: usize,
    layout: SplitLayout,
    room: &gametunnel_core::couch::Session,
    audio: bool,
) -> Result<(), String> {
    let [_, _, width, height] = layout.regions[0];
    let host = layout
        .host_view
        .then(|| host_view::View::open(handle, width, height))
        .transpose()?;
    let input = room.clone();

    let status = room.clone();
    gametunnel_controller_test::run_split(
        id,
        (layout.width, layout.height),
        layout.regions,
        move |slot| input.slot_input(slot),
        super::stream_output(room, audio),
        move |text| status.set_status(text),
        host.map(|view| move |pixels: &[u8]| view.send(pixels)),
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guest() -> String {
        iroh::SecretKey::generate().public().to_string()
    }

    fn layout() -> SplitLayout {
        SplitLayout {
            width: 1920,
            height: 1080,
            host_view: true,
            regions: vec![[0, 0, 960, 1080], [960, 0, 960, 1080]],
            guests: vec![guest()],
            full_guests: None,
        }
    }

    #[test]
    fn full_window_is_explicit_and_limited_to_assigned_guests() {
        let mut sample = layout();
        sample.full_guests = Some(vec![guest()]);
        assert!(sample.validate().is_err());
        let id = sample.guests[0].clone();
        sample.full_guests = Some(vec![id.clone(), id.clone()]);
        assert!(sample.validate().is_err());
        sample.full_guests = Some(vec![id]);
        assert!(sample.validate().is_ok());
    }

    #[test]
    fn layout_accepts_adjacent_custom_rectangles_in_player_order() {
        let mut sample = layout();
        assert!(sample.validate().is_ok());
        sample.regions = vec![
            [1190, 0, 730, 1080],
            [0, 0, 1180, 504],
            [25, 550, 550, 500],
            [600, 540, 585, 540],
        ];
        sample.guests.extend([guest(), guest()]);
        let ids = sample.validate().unwrap();
        assert_eq!(
            ids.iter().map(ToString::to_string).collect::<Vec<_>>(),
            sample.guests
        );
        sample.guests.push(guest());
        sample.regions.push([0, 505, 32, 32]);
        assert!(sample.validate().is_err());
    }

    #[test]
    fn layout_checks_edges_and_seats_before_starting_a_session() {
        let mut sample = layout();
        for bad in [
            [959, 0, 960, 1080],
            [960, 0, 961, 1080],
            [960, 0, 960, 1081],
            [960, 0, 0, 32],
            [960, 0, 31, 1080],
            [u16::MAX, 0, 100, 100],
        ] {
            sample.regions[1] = bad;
            assert!(sample.validate().is_err());
        }
        let mut sample = layout();
        sample.regions[1] = [960, 0, 960, 540];
        sample.regions.push([960, 540, 960, 540]);
        assert!(sample.validate().is_err());
        sample.guests.push(sample.guests[0].clone());
        assert!(sample.validate().is_err());
        sample.guests[1] = "ungültig".into();
        assert!(sample.validate().is_err());
        assert!(selection("0").is_err());
        assert!(selection("Spiel.exe").is_err());
    }

    #[test]
    fn local_view_is_centered_without_stretching_or_cutting_off_the_hud() {
        assert_eq!(fit(960, 1080, 1920, 1080), [480, 0, 960, 1080]);
        assert_eq!(fit(1920, 540, 1920, 1080), [0, 270, 1920, 540]);
        assert_eq!(fit(640, 360, 1920, 1080), [0, 0, 1920, 1080]);
        assert_eq!(fit(641, 360, 1280, 720), [0, 0, 1280, 719]);
    }
}
