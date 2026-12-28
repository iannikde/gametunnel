//! Couch-Koop: Nur der Host führt das Spiel aus. Der Gast sieht Einzelbilder
//! und kann genau ein fest belegtes Gamepad bedienen. Kein lokaler Serverport.
mod pong;
mod sound;
mod telemetry;
mod viewer;

use bytes::Bytes;
use iroh::EndpointId;
use std::sync::{
    Arc, Mutex, MutexGuard,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};
use tokio::sync::{Semaphore, watch};
use tokio_util::sync::CancellationToken;

use crate::web::WebError;

pub(crate) use sound::play_sound;
pub(crate) use telemetry::ViewerContext;
pub(crate) use viewer::{http_response, play};

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CouchMode {
    Pong,
    Window,
    Split,
}

/// Zielgröße für das gesamte Fenster vor der Aufteilung auf die Spieler.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamResolution {
    Auto,
    P360,
    P540,
    P720,
    #[default]
    P1080,
}

const HEIGHTS: [u32; 5] = [180, 360, 540, 720, 1080];

impl StreamResolution {
    fn height(self, quality: &AtomicU8) -> u32 {
        match self {
            Self::Auto => HEIGHTS[usize::from(quality.load(Ordering::Relaxed))],
            Self::P360 => 360,
            Self::P540 => 540,
            Self::P720 => 720,
            Self::P1080 => 1080,
        }
    }
}

/// Maximale Bildrate der laufenden Runde, unabhängig von der Auflösung.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StreamFps {
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "15")]
    Fps15,
    #[default]
    #[serde(rename = "30")]
    Fps30,
    #[serde(rename = "60")]
    Fps60,
}

impl StreamFps {
    pub fn interval(self) -> Duration {
        let rate = match self {
            Self::Fps15 => 15,
            Self::Fps30 => 30,
            Self::Auto | Self::Fps60 => 60,
        };
        Duration::from_secs(1) / rate
    }
}

/// Mittelwerte der letzten Sekunde auf dem Host. Zusammen mit den Werten des
/// Browsers zeigen sie, an welcher Stelle Bilder verloren gehen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct CaptureTiming {
    /// Bilder pro Sekunde, die Windows vom Spiel geliefert hat.
    pub fps: u32,
    /// Millisekunden, um ein Bild von der Grafikkarte zu holen.
    pub copy: u32,
    /// Millisekunden, um ein Bild zu verkleinern und zu komprimieren.
    pub encode: u32,
}

/// XInput-Tasten, beide Sticks (LX, LY, RX, RY) und analoge Trigger (LT, RT).
pub type GamepadInput = (u16, [i16; 4], [u8; 2]);

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
struct Pad {
    buttons: u16,
    axes: [i16; 4],
    triggers: [u8; 2],
    second: i8,
}

impl Pad {
    fn parse(data: &[u8], local_pong: bool) -> Option<Self> {
        let (&[lo, hi, x0, x1, y0, y1], extra) = data.split_first_chunk::<6>()?;
        let buttons = u16::from_le_bytes([lo, hi]);
        // Nur Spieltasten, einschließlich L3/R3. Keine Systemtasten.
        if buttons & !0xf3ff != 0 {
            return None;
        }
        let (rx, ry, triggers, second) = match *extra {
            // Bisheriges Format und Pong. Nur der lokale Spieler darf den zweiten Schläger bedienen.
            [other] if other == 0 || local_pong && matches!(other, 1 | 255) => {
                (0, 0, [0; 2], other as i8)
            }
            [a, b, c, d, lt, rt] if !local_pong => (
                i16::from_le_bytes([a, b]),
                i16::from_le_bytes([c, d]),
                [lt, rt],
                0,
            ),
            _ => return None,
        };
        Some(Self {
            buttons,
            axes: [
                i16::from_le_bytes([x0, x1]),
                i16::from_le_bytes([y0, y1]),
                rx,
                ry,
            ],
            triggers,
            second,
        })
    }

    fn vertical(self) -> f32 {
        let y = self.axes[1];
        match self.buttons & 3 {
            1 => 1.,
            2 => -1.,
            _ if y.unsigned_abs() > 6000 => f32::from(y) / 32768.,
            _ => 0.,
        }
    }
}

struct Seat {
    permit: Semaphore,
    pad: Mutex<Option<(Instant, Pad)>>,
}
impl Seat {
    fn new() -> Self {
        Self {
            permit: Semaphore::new(1),
            pad: Mutex::new(None),
        }
    }

    fn update(&self, pad: Option<Pad>) {
        *self.pad.lock().unwrap_or_else(|e| e.into_inner()) = pad.map(|p| (Instant::now(), p));
    }

    fn read(&self) -> Pad {
        self.pad
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .filter(|(at, _)| at.elapsed() < Duration::from_millis(250))
            .map(|(_, pad)| pad)
            .unwrap_or_default()
    }

    fn occupied(&self) -> bool {
        self.permit.available_permits() == 0
    }
}

// Auch der Abbruch einer laufenden Anfrage muss das Gamepad sofort loslassen.
struct Player<'a> {
    seat: &'a Seat,
    sound: Option<&'a sound::Sound>,
    private_frame: Option<&'a watch::Sender<Bytes>>,
    _permit: tokio::sync::SemaphorePermit<'a>,
}
impl Drop for Player<'_> {
    fn drop(&mut self) {
        self.seat.update(None);
        if let Some(sound) = self.sound {
            sound.revoke();
        }
        // Den Ausschnitt vor der Freigabe des Platzes verwerfen. Ein neuer
        // Browser beginnt immer mit einem leeren Bild und neutralem Gamepad.
        if let Some(frame) = self.private_frame {
            frame.send_replace(Bytes::new());
        }
    }
}

#[derive(Clone)]
pub struct Session(Arc<Inner>, Option<ViewerContext>);

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Playback {
    generation: u64,
    paused: bool,
}

#[derive(Default)]
struct Round {
    stop: CancellationToken,
    quality: watch::Sender<(StreamResolution, StreamFps)>,
    playback: watch::Sender<Playback>,
    timing: Mutex<Option<CaptureTiming>>,
}

struct Inner {
    mode: CouchMode,
    round: Arc<Round>,
    host: Seat,
    guest: Seat,
    picture: watch::Sender<Bytes>,
    sound: sound::Sound,
    level: AtomicU8,
    next_frame: Mutex<Option<Instant>>,
    full_guests: Vec<EndpointId>,
    status: watch::Sender<String>,
    // Nur die Runde auf dem Host kennt die Zuordnungen. Gast-Sitzungen behalten
    // ausschließlich ihren eigenen Platz und teilen sich die Streamsteuerung.
    guests: Vec<(EndpointId, Session)>,
    index: usize,
}

impl Session {
    pub fn new(mode: CouchMode) -> Self {
        Self::create(mode, Arc::default(), 0, Vec::new(), Vec::new())
    }

    fn create(
        mode: CouchMode,
        round: Arc<Round>,
        index: usize,
        guests: Vec<(EndpointId, Self)>,
        full_guests: Vec<EndpointId>,
    ) -> Self {
        Self(
            Arc::new(Inner {
                mode,
                round,
                guests,
                index,
                host: Seat::new(),
                guest: Seat::new(),
                picture: watch::channel(Bytes::new()).0,
                sound: sound::Sound::default(),
                level: AtomicU8::new(2),
                next_frame: Mutex::default(),
                full_guests,
                status: watch::channel("Warte auf das Spiel …".into()).0,
            }),
            None,
        )
    }

    /// Die Reihenfolge legt für die ganze Runde fest, welcher Gast welchen
    /// Bildstrom und welches Gamepad erhält. Gastindex 1 entspricht Spieler 2.
    pub fn split(guests: Vec<EndpointId>) -> Result<Self, WebError> {
        Self::split_with_views(guests, Vec::new())
    }

    /// Die Auswahl des Hosts bleibt für die ganze Runde an die IDs gebunden.
    pub fn split_with_views(
        guests: Vec<EndpointId>,
        full_guests: Vec<EndpointId>,
    ) -> Result<Self, WebError> {
        if !(1..=3).contains(&guests.len())
            || full_guests.len() > guests.len()
            || full_guests
                .iter()
                .enumerate()
                .any(|(i, id)| !guests.contains(id) || full_guests[..i].contains(id))
            || guests
                .iter()
                .enumerate()
                .any(|(i, id)| guests[..i].contains(id))
        {
            return Err(WebError::InvalidSeats);
        }
        // Alle Plätze erhalten Bilder aus derselben Aufnahme.
        let round = Arc::<Round>::default();
        let guests = guests
            .into_iter()
            .enumerate()
            .map(|(i, id)| {
                (
                    id,
                    Self::create(
                        CouchMode::Split,
                        round.clone(),
                        i + 1,
                        Vec::new(),
                        Vec::new(),
                    ),
                )
            })
            .collect();
        Ok(Self::create(
            CouchMode::Split,
            round,
            0,
            guests,
            full_guests,
        ))
    }

    pub(crate) fn full_guests(&self) -> &[EndpointId] {
        &self.0.full_guests
    }

    pub fn full_window_slots(&self) -> Vec<bool> {
        self.split_guests()
            .map(|id| self.full_guests().contains(id))
            .collect()
    }

    /// Nur die Kopie für diese Einladung erhält Zugang zum aktuellen Verbindungsweg.
    pub(crate) fn attach_viewer(&mut self, viewer: ViewerContext) {
        self.1 = Some(viewer);
    }

    pub fn set_quality(&self, resolution: StreamResolution, fps: StreamFps) {
        self.0.round.quality.send_replace((resolution, fps));
    }

    pub fn set_resolution(&self, resolution: StreamResolution) {
        self.0.round.quality.send_modify(|q| q.0 = resolution);
    }

    pub(crate) fn resolution(&self) -> StreamResolution {
        self.0.round.quality.borrow().0
    }

    pub fn set_fps(&self, fps: StreamFps) {
        self.0.round.quality.send_modify(|q| q.1 = fps);
    }

    pub fn fps(&self) -> StreamFps {
        self.0.round.quality.borrow().1
    }

    /// Bei Automatik bestimmt die Bestätigungszeit des jeweiligen Browsers
    /// über dessen Bildrate. Eine langsame Verbindung bremst keinen Mitspieler.
    pub fn effective_fps(&self) -> StreamFps {
        match self.fps() {
            StreamFps::Auto => match self.0.level.load(Ordering::Relaxed) {
                0 | 1 => StreamFps::Fps15,
                2 => StreamFps::Fps30,
                _ => StreamFps::Fps60,
            },
            fixed => fixed,
        }
    }

    /// Die Aufnahme läuft im Takt des schnellsten verbundenen Gasts.
    pub fn capture_interval(&self) -> Duration {
        if self.mode() != CouchMode::Split || self.fps() != StreamFps::Auto {
            return self.effective_fps().interval();
        }
        self.0
            .guests
            .iter()
            .filter(|(_, s)| s.0.picture.receiver_count() > 0)
            .map(|(_, s)| s.effective_fps().interval())
            .min()
            .unwrap_or(StreamFps::Fps15.interval())
    }

    pub fn paused(&self) -> bool {
        self.0.round.playback.borrow().paused
    }

    /// Bereits aufgenommene Bilder und Eingaben gelten nur bis zur Pause.
    pub fn stream_generation(&self) -> Option<u64> {
        let state = self.0.round.playback.borrow();
        (!state.paused).then_some(state.generation)
    }

    pub fn set_paused(&self, paused: bool) {
        self.0.round.playback.send_if_modified(|state| {
            if state.paused == paused {
                return false;
            }
            state.paused = paused;
            if paused {
                state.generation += 1;
                for slot in std::iter::once(self).chain(self.0.guests.iter().map(|(_, s)| s)) {
                    slot.0.host.update(None);
                    slot.0.guest.update(None);
                    slot.0.picture.send_replace(Bytes::new());
                }
            }
            true
        });
    }

    pub fn set_capture_timing(&self, timing: CaptureTiming) {
        *self.timing() = Some(timing);
    }

    fn timing(&self) -> MutexGuard<'_, Option<CaptureTiming>> {
        self.0
            .round
            .timing
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn split_guests(&self) -> impl Iterator<Item = &EndpointId> {
        self.0.guests.iter().map(|(id, _)| id)
    }

    pub(crate) fn guest_view(&self, id: &EndpointId) -> Result<(Self, usize), WebError> {
        let (_, guest) = self
            .0
            .guests
            .iter()
            .find(|(assigned, _)| assigned == id)
            .ok_or(WebError::Unassigned)?;
        Ok((guest.clone(), guest.0.index + 1))
    }

    fn guest_at(&self, index: usize) -> Option<&Self> {
        self.0
            .guests
            .get(index.checked_sub(1)?)
            .map(|(_, room)| room)
    }

    /// Nur die Gäste steuern virtuelle Controller.
    pub fn slot_input(&self, index: usize) -> Option<GamepadInput> {
        self.guest_at(index)?.read_input()
    }

    /// Nur verbundene Gäste brauchen kodierte Bilder.
    pub fn stream_height(&self, index: usize) -> Option<u32> {
        let room = match (self.mode(), index) {
            (CouchMode::Window, 1) => &self.0,
            (CouchMode::Split, _) => &self.guest_at(index)?.0,
            _ => return None,
        };
        if self.stopped() || self.paused() || room.picture.receiver_count() == 0 {
            return None;
        }
        Some(self.resolution().height(&room.level))
    }

    /// Bei unterschiedlichen Bildraten bereits vor dem Kodieren überspringen.
    pub fn capture_height(&self, index: usize) -> Option<u32> {
        let height = self.stream_height(index)?;
        if self.mode() == CouchMode::Split && self.fps() == StreamFps::Auto {
            let guest = self.guest_at(index)?;
            let interval = guest.effective_fps().interval();
            if interval > self.capture_interval() && !guest.frame_due(Instant::now(), interval) {
                return None;
            }
        }
        Some(height)
    }

    fn frame_due(&self, now: Instant, interval: Duration) -> bool {
        let mut next = self.0.next_frame.lock().unwrap_or_else(|e| e.into_inner());
        let due = next.unwrap_or(now);
        // Zittern um die Sollzeit darf kein ganzes Bild kosten. Die Bilder
        // kommen im Takt des Spiels und nicht mehr nach einer festen Uhr.
        if now + interval / 8 < due {
            return false;
        }
        *next = Some(if due + interval <= now {
            now + interval
        } else {
            due + interval
        });
        true
    }

    pub fn slot_frame(&self, index: usize, jpeg: Vec<u8>) {
        if let Some(guest) = self.guest_at(index) {
            guest.publish(jpeg);
        }
    }

    pub fn mode(&self) -> CouchMode {
        self.0.mode
    }

    pub fn stop(&self) {
        self.0.round.stop.cancel();
    }

    pub(crate) fn cancellation(&self) -> CancellationToken {
        self.0.round.stop.child_token()
    }

    pub fn stopped(&self) -> bool {
        self.0.round.stop.is_cancelled()
    }

    pub fn input(&self) -> Option<GamepadInput> {
        if self.mode() == CouchMode::Split {
            return None;
        }
        self.read_input()
    }

    fn read_input(&self) -> Option<GamepadInput> {
        if self.stopped() {
            return None;
        }
        if self.paused() {
            return Some(GamepadInput::default());
        }
        let pad = self.0.guest.read();
        Some((pad.buttons, pad.axes, pad.triggers))
    }

    pub fn frame(&self, jpeg: Vec<u8>) {
        // Ein ungeteilter Frame darf niemals in einer Split-Runde landen.
        if self.mode() != CouchMode::Split {
            self.publish(jpeg);
        }
    }

    fn publish(&self, jpeg: Vec<u8>) {
        let state = self.0.round.playback.borrow();
        if !self.stopped() && !state.paused && !jpeg.is_empty() && jpeg.len() <= 4 * 1024 * 1024 {
            // Bei noch fehlendem Gast keine Aufnahme des Spielfensters aufheben.
            let _ = self.0.picture.send(Bytes::from(jpeg));
        }
    }

    pub fn set_status(&self, status: String) {
        self.0.status.send_if_modified(|old| {
            if *old == status {
                return false;
            }
            *old = status;
            true
        });
    }

    pub fn status(&self) -> String {
        let status = self.0.status.borrow().clone();
        if !self.stopped() && !self.0.guests.is_empty() {
            let count = self
                .0
                .guests
                .iter()
                .filter(|(_, slot)| slot.0.guest.occupied())
                .count();
            format!("Gäste verbunden: {count}/{}. {status}", self.0.guests.len())
        } else if !self.stopped() && self.0.guest.occupied() {
            format!("Gast verbunden. {status}")
        } else {
            status
        }
    }

    pub(crate) fn start_pong(&self) {
        let session = self.clone();
        std::thread::spawn(move || {
            let mut game = pong::Pong::default();
            let mut previous = Instant::now();
            let mut next_frame = previous;
            let mut occupied = false;
            while !session.stopped() {
                let start = Instant::now();
                let room = &session.0;
                let guest = room.guest.occupied();
                if occupied != guest {
                    game = pong::Pong::default();
                    occupied = guest;
                }
                if session.paused() {
                    session.set_status("Pong pausiert.".into());
                } else if room.host.occupied() {
                    let one = room.host.read();
                    let two = if guest {
                        room.guest.read().vertical()
                    } else {
                        f32::from(one.second)
                    };
                    game.tick([one.vertical(), two], start.duration_since(previous));
                    session.set_status(game.caption());
                    if let Some(frame) = game.picture() {
                        session.frame(frame);
                    }
                } else {
                    session.set_status("Der Host muss Pong im Browser öffnen.".into());
                }
                previous = start;
                let now = Instant::now();
                next_frame = (next_frame + session.capture_interval()).max(now);
                std::thread::sleep(next_frame - now);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_options_have_precise_intervals_and_are_strictly_validated() {
        assert_eq!(StreamFps::default(), StreamFps::Fps30);
        assert_eq!(
            serde_json::from_str::<StreamFps>(r#""auto""#).unwrap(),
            StreamFps::Auto
        );
        for (rate, expected) in [
            (15u32, StreamFps::Fps15),
            (30, StreamFps::Fps30),
            (60, StreamFps::Fps60),
        ] {
            let json = format!(r#""{rate}""#);
            assert_eq!(serde_json::to_string(&expected).unwrap(), json);
            assert_eq!(serde_json::from_str::<StreamFps>(&json).unwrap(), expected);
            assert_eq!(expected.interval(), Duration::from_secs(1) / rate);
        }
        for invalid in ["60", r#""0""#, r#""31""#, r#""600""#, "null"] {
            assert!(serde_json::from_str::<StreamFps>(invalid).is_err());
        }
    }

    #[test]
    fn slower_seats_skip_encoding_and_do_not_catch_up_after_a_pause() {
        let room = Session::new(CouchMode::Window);
        let interval = StreamFps::Fps15.interval();
        let mut start = Instant::now();
        for _ in 0..2 {
            assert!(room.frame_due(start, interval));
            for tick in 1..4 {
                assert!(!room.frame_due(start + interval * tick / 4, interval));
            }
            assert!(room.frame_due(start + interval, interval));
            start += Duration::from_secs(10);
        }
    }

    #[test]
    fn split_guests_follow_live_fps_changes_only_in_their_session() {
        let ids = [
            iroh::SecretKey::generate().public(),
            iroh::SecretKey::generate().public(),
        ];
        let room = Session::split(Vec::from(ids)).unwrap();
        let other = Session::new(CouchMode::Window);
        let [one, two] = ids.map(|id| room.guest_view(&id).unwrap().0);
        for rate in [StreamFps::Fps60, StreamFps::Fps15] {
            room.set_fps(rate);
            assert_eq!(room.fps(), rate);
            assert_eq!(one.fps(), rate);
            assert_eq!(two.fps(), rate);
            assert_eq!(other.fps(), StreamFps::Fps30);
        }
    }

    #[test]
    fn split_accepts_only_unique_guests_and_never_uses_a_fallback_frame() {
        let [a, b, c, d] = std::array::from_fn(|_| iroh::SecretKey::generate().public());
        for invalid in [vec![], vec![a, a], vec![a, b, c, d]] {
            assert!(matches!(
                Session::split(invalid),
                Err(WebError::InvalidSeats)
            ));
        }
        let room = Session::split(vec![a, b, c]).unwrap();
        let (guest, player) = room.guest_view(&c).unwrap();
        assert_eq!(player, 4);
        assert!(guest.guest_view(&b).is_err());
        assert!(room.guest_view(&d).is_err());
        assert!(room.slot_input(0).is_none());
        assert!(room.slot_input(4).is_none());
        assert_eq!(room.slot_input(3), Some(GamepadInput::default()));
        let host_picture = room.0.picture.subscribe();
        let guest_picture = guest.0.picture.subscribe();
        room.frame(vec![7]);
        room.slot_frame(4, vec![8]);
        assert!(!host_picture.has_changed().unwrap());
        assert!(!guest_picture.has_changed().unwrap());
        room.slot_frame(0, vec![1]);
        room.slot_frame(3, vec![4]);
        assert_eq!(room.stream_height(0), None);
        assert!(!host_picture.has_changed().unwrap());
        assert!(host_picture.borrow().is_empty());
        assert_eq!(guest_picture.borrow().as_ref(), &[4]);
        room.stop();
        assert!(guest.stopped());
        assert!(room.slot_input(3).is_none());
    }

    #[test]
    fn full_window_permissions_follow_the_selected_id_not_the_order_of_clicks() {
        let [a, b, c, other] = std::array::from_fn(|_| iroh::SecretKey::generate().public());
        for invalid in [vec![other], vec![a, a]] {
            assert!(Session::split_with_views(vec![a, b, c], invalid).is_err());
        }
        let room = Session::split_with_views(vec![a, b, c], vec![c, a]).unwrap();
        assert_eq!(room.full_window_slots(), [true, false, true]);
        assert_eq!(room.guest_view(&b).unwrap().1, 3);
        assert!(room.guest_view(&a).unwrap().0.full_guests().is_empty());
        assert_eq!(
            Session::split(vec![a, b, c]).unwrap().full_window_slots(),
            [false; 3]
        );
    }

    #[test]
    fn one_pad_only_and_old_input_expires() {
        assert_eq!(Pad::parse(&[0, 4, 0, 0, 0, 0, 0], false), None);
        assert_eq!(Pad::parse(&[0, 0, 0, 0, 0, 0, 1], false), None);
        let room = Session::new(CouchMode::Window);
        let pad = Pad::parse(&[1, 16, 0, 0, 0, 128, 0], false).unwrap();
        room.0.guest.update(Some(pad));
        assert_eq!(room.input(), Some((4097, [0, -32768, 0, 0], [0; 2])));
        room.0.guest.pad.lock().unwrap().as_mut().unwrap().0 -= Duration::from_secs(1);
        assert_eq!(room.input(), Some(GamepadInput::default()));
        room.stop();
        assert_eq!(room.input(), None);
    }

    #[test]
    fn full_gamepad_values_are_scoped_to_the_assigned_guest() {
        let [a, b] = std::array::from_fn(|_| iroh::SecretKey::generate().public());
        let room = Session::split(vec![a, b]).unwrap();
        let (guest, _) = room.guest_view(&b).unwrap();
        let bytes = [0xc1, 0x10, 7, 0, 20, 0, 1, 128, 255, 127, 253, 85];
        guest.0.guest.update(Pad::parse(&bytes, false));
        assert_eq!(
            room.slot_input(2),
            Some((0x10c1, [7, 20, -32767, 32767], [253, 85]))
        );
        assert_eq!(room.slot_input(1), Some(GamepadInput::default()));
        guest.0.guest.update(None);
        assert_eq!(room.slot_input(2), Some(GamepadInput::default()));
    }

    #[test]
    fn extended_input_never_enables_system_buttons_or_local_pong_keys() {
        for reserved in [4, 8] {
            let mut packet = [0; 12];
            packet[1] = reserved;
            assert_eq!(Pad::parse(&packet, false), None);
        }
        assert_eq!(Pad::parse(&[0; 11], false), None);
        assert_eq!(Pad::parse(&[0; 13], false), None);
        assert_eq!(Pad::parse(&[0; 12], true), None);
        assert_eq!(
            Pad::parse(&[0, 0, 0, 0, 0, 0, 255], true).unwrap().second,
            -1
        );
    }
}
