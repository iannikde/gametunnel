//! Der Host sieht die Vorschau lokal. Für jeden Gast gibt es nur seinen
//! vorab gewählten Bildausschnitt oder das ganze Spiel und eine eigene Steuerung.
use crate::commands::{CommandError, endpoint_id};
use crate::state::AppState;
use gametunnel_core::couch::Session;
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
    // Nur Gastplätze ab Spieler 2. Kein Bereich nur bei ausdrücklich
    // freigegebenem Vollbild, sonst x, y, Breite, Höhe in Originalpixeln.
    regions: Vec<Option<[u16; 4]>>,
    guests: Vec<String>,
    #[ts(optional)]
    full_guests: Option<Vec<String>>,
}

impl SplitLayout {
    fn session(&self) -> Result<Session, CommandError> {
        let full = self.full_guests.as_deref().unwrap_or_default();
        if !(1..=3).contains(&self.guests.len())
            || self.regions.len() != self.guests.len()
            || full.len() > self.guests.len()
        {
            return Err(CommandError::invalid(
                "Wähle für jeden Gast genau einen Platz.",
            ));
        }
        let guests = self
            .guests
            .iter()
            .map(|id| endpoint_id(id))
            .collect::<Result<Vec<_>, _>>()?;
        let full = full
            .iter()
            .map(|id| endpoint_id(id))
            .collect::<Result<Vec<_>, _>>()?;
        let room = Session::split_with_views(guests, full)?;
        self.validate_regions(&room.full_window_slots())?;
        Ok(room)
    }

    fn validate_regions(&self, full: &[bool]) -> Result<(), CommandError> {
        if !(1..=8192).contains(&self.width)
            || !(1..=8192).contains(&self.height)
            || self.width * self.height > 12_000_000
        {
            return Err(CommandError::invalid(
                "Verkleinere das Spielfenster und erstelle eine neue Vorschau.",
            ));
        }
        for (index, region) in self.regions.iter().enumerate() {
            if region.is_none() != full[index] {
                return Err(CommandError::invalid(
                    "Prüfe für jeden Gast den Ausschnitt oder die Freigabe des ganzen Bildes.",
                ));
            }
            let Some(rect) = region else { continue };
            let [x, y, w, h] = rect.map(u32::from);
            if w < 32 || h < 32 || x + w > self.width || y + h > self.height {
                return Err(CommandError::invalid(
                    "Wähle mindestens 32 × 32 Pixel innerhalb des Spielbilds.",
                ));
            }
            if self.regions[..index].iter().flatten().any(|other| {
                let [a, b, c, d] = other.map(u32::from);
                x < a + c && a < x + w && y < b + d && b < y + h
            }) {
                return Err(CommandError::invalid(
                    "Die Bildausschnitte dürfen sich nicht überlappen.",
                ));
            }
        }
        Ok(())
    }
}

fn selection(window_id: &str) -> Result<u64, CommandError> {
    window_id
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)
        .ok_or_else(|| CommandError::invalid("Wähle das Spielfenster erneut aus."))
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
    fps: Option<gametunnel_core::couch::StreamFps>,
) -> Result<(), CommandError> {
    let id = selection(&window_id)?;
    let room = layout.session()?;
    #[cfg(windows)]
    {
        let mut last = state.split_preview.try_lock().map_err(|_| busy())?;
        if *last != Some((id, layout.width, layout.height)) {
            return Err(CommandError::invalid(
                "Erstelle zuerst eine Vorschau des gewählten Spielfensters.",
            ));
        }
        gametunnel_controller_test::validate_window(id)
            .map_err(|e| CommandError::failed(e.to_string()))?;
        let settings = state.tunnel()?.host.stream_settings()?;
        room.set_quality(
            resolution.unwrap_or(settings.resolution),
            fps.unwrap_or(settings.fps),
        );
        room.set_status("Spielerplätze werden vorbereitet …".into());
        state.tunnel()?.host.add_split(room.clone())?;
        *last = None;
        std::thread::spawn(move || {
            let outcome = run(id, layout, &room, audio.unwrap_or_default());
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
        let _ = (id, room, state, audio, resolution, fps);
        Err(CommandError::invalid(
            "Split-Screen benötigt Windows 11 x64.",
        ))
    }
}

#[cfg(windows)]
fn run(id: u64, layout: SplitLayout, room: &Session, audio: bool) -> Result<(), String> {
    let input = room.clone();
    let status = room.clone();
    gametunnel_controller_test::run_split(
        id,
        (layout.width, layout.height),
        layout.regions,
        move |slot| input.slot_input(slot),
        super::stream_output(room, audio),
        move |text| status.set_status(text),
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
            regions: vec![Some([960, 0, 960, 1080])],
            guests: vec![guest()],
            full_guests: None,
        }
    }

    #[test]
    fn only_guests_have_regions_and_the_host_view_option_is_rejected() {
        let mut sample = layout();
        assert_eq!(sample.session().unwrap().full_window_slots(), [false]);
        // Auch die linke Hälfte kann dem Gast gehören.
        sample.regions[0] = Some([0, 0, 960, 1080]);
        assert!(sample.session().is_ok());
        sample.regions.push(Some([960, 0, 960, 1080]));
        assert!(sample.session().is_err());
        let stale = serde_json::json!({
            "width": 1920, "height": 1080, "guests": sample.guests,
            "regions": [[960, 0, 960, 1080]], "host_view": true
        });
        assert!(serde_json::from_value::<SplitLayout>(stale).is_err());
    }

    #[test]
    fn full_window_is_explicit_and_limited_to_assigned_guests() {
        let mut sample = layout();
        sample.regions[0] = None;
        assert!(sample.session().is_err());
        sample.full_guests = Some(vec![guest()]);
        assert!(sample.session().is_err());
        let id = sample.guests[0].clone();
        sample.full_guests = Some(vec![id.clone()]);
        assert_eq!(sample.session().unwrap().full_window_slots(), [true]);
        sample.guests.push(guest());
        sample.regions.push(Some([0, 0, 960, 1080]));
        assert_eq!(sample.session().unwrap().full_window_slots(), [true, false]);
        sample.regions.swap(0, 1);
        assert!(sample.session().is_err());
        sample.regions.fill(None);
        sample.full_guests = Some(vec![id.clone(), id]);
        assert!(sample.session().is_err());
        sample.full_guests = Some(sample.guests.clone());
        assert_eq!(sample.session().unwrap().full_window_slots(), [true, true]);
    }

    #[test]
    fn layout_accepts_adjacent_custom_rectangles_in_player_order() {
        let mut sample = layout();
        sample.regions = vec![
            Some([0, 0, 1180, 504]),
            Some([25, 550, 550, 500]),
            Some([600, 540, 585, 540]),
        ];
        sample.guests.extend([guest(), guest()]);
        assert_eq!(sample.session().unwrap().full_window_slots(), [false; 3]);
        sample.guests.push(guest());
        sample.regions.push(Some([0, 505, 32, 32]));
        assert!(sample.session().is_err());
    }

    #[test]
    fn layout_checks_edges_and_seats_before_starting_a_session() {
        let mut sample = layout();
        for bad in [
            [960, 0, 961, 1080],
            [960, 0, 960, 1081],
            [960, 0, 0, 32],
            [960, 0, 31, 1080],
            [u16::MAX, 0, 100, 100],
        ] {
            sample.regions[0] = Some(bad);
            assert!(sample.session().is_err());
        }
        let mut sample = layout();
        sample.regions.push(Some([0, 0, 960, 1080]));
        assert!(sample.session().is_err());
        sample.guests.push(sample.guests[0].clone());
        assert!(sample.session().is_err());
        sample.guests[1] = "ungültig".into();
        assert!(sample.session().is_err());
        assert!(selection("0").is_err());
        assert!(selection("Spiel.exe").is_err());
    }
}
