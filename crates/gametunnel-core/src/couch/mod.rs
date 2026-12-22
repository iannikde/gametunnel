//! Couch-Koop: Nur der Host führt das Spiel aus. Der Gast sieht Einzelbilder
//! und kann genau ein fest belegtes Gamepad bedienen. Kein lokaler Serverport.
mod pong;
mod sound;
mod viewer;

use bytes::Bytes;
use iroh::EndpointId;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};
use tokio::sync::{Semaphore, watch};
use tokio_util::sync::CancellationToken;

use crate::web::WebError;

pub(crate) use sound::play_sound;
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
pub struct Session(Arc<Inner>);

struct Inner {
    mode: CouchMode,
    stop: CancellationToken,
    host: Seat,
    guest: Seat,
    picture: watch::Sender<Bytes>,
    sound: sound::Sound,
    quality: AtomicU8,
    resolution: Mutex<StreamResolution>,
    full_guests: Vec<EndpointId>,
    status: watch::Sender<String>,
    // Nur die lokale Vorschau kennt die Zuordnungen. Gast-Sitzungen behalten
    // ausschließlich ihren eigenen Platz und teilen sich das Stoppsignal.
    guests: Vec<(EndpointId, Session)>,
    index: usize,
}

impl Session {
    pub fn new(mode: CouchMode) -> Self {
        Self::create(mode, CancellationToken::new(), 0, Vec::new(), Vec::new())
    }

    fn create(
        mode: CouchMode,
        stop: CancellationToken,
        index: usize,
        guests: Vec<(EndpointId, Self)>,
        full_guests: Vec<EndpointId>,
    ) -> Self {
        Self(Arc::new(Inner {
            mode,
            stop,
            guests,
            index,
            host: Seat::new(),
            guest: Seat::new(),
            picture: watch::channel(Bytes::new()).0,
            sound: sound::Sound::default(),
            quality: AtomicU8::new(2),
            resolution: Mutex::default(),
            full_guests,
            status: watch::channel("Warte auf das Spiel …".into()).0,
        }))
    }

    /// Platz 0 ist die lokale Vorschau. Die Reihenfolge der Gäste legt für
    /// die ganze Runde fest, wer welchen Ausschnitt und welches Gamepad erhält.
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
        let stop = CancellationToken::new();
        let guests = guests
            .into_iter()
            .enumerate()
            .map(|(i, id)| {
                (
                    id,
                    Self::create(
                        CouchMode::Split,
                        stop.clone(),
                        i + 1,
                        Vec::new(),
                        Vec::new(),
                    ),
                )
            })
            .collect();
        Ok(Self::create(CouchMode::Split, stop, 0, guests, full_guests))
    }

    pub(crate) fn full_guests(&self) -> &[EndpointId] {
        &self.0.full_guests
    }

    pub fn full_window_slots(&self) -> Vec<bool> {
        self.split_guests()
            .map(|id| self.full_guests().contains(id))
            .collect()
    }

    pub fn set_resolution(&self, resolution: StreamResolution) {
        *self.0.resolution.lock().unwrap_or_else(|e| e.into_inner()) = resolution;
    }

    pub(crate) fn resolution(&self) -> StreamResolution {
        *self.0.resolution.lock().unwrap_or_else(|e| e.into_inner())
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

    /// Die Vorschau steuert keinen virtuellen Controller.
    pub fn slot_input(&self, index: usize) -> Option<GamepadInput> {
        self.guest_at(index)?.read_input()
    }

    /// Keine JPEG-Kodierung für leere Plätze. Der lokale Bildausschnitt
    /// für die vergrößerte Hostansicht bleibt davon unabhängig.
    pub fn stream_height(&self, index: usize) -> Option<u32> {
        let room = match (self.mode(), index) {
            (CouchMode::Window, 1) | (CouchMode::Split, 0) => &self.0,
            (CouchMode::Split, _) => &self.guest_at(index)?.0,
            _ => return None,
        };
        if self.stopped() || room.picture.receiver_count() == 0 {
            return None;
        }
        Some(self.resolution().height(&room.quality))
    }

    pub fn slot_frame(&self, index: usize, jpeg: Vec<u8>) {
        if index == 0 && !self.0.guests.is_empty() {
            self.publish(jpeg);
        } else if let Some(guest) = self.guest_at(index) {
            guest.publish(jpeg);
        }
    }

    pub fn mode(&self) -> CouchMode {
        self.0.mode
    }

    pub fn stop(&self) {
        self.0.stop.cancel();
    }

    pub(crate) fn cancellation(&self) -> CancellationToken {
        self.0.stop.child_token()
    }

    pub fn stopped(&self) -> bool {
        self.0.stop.is_cancelled()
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
        if !self.stopped() && !jpeg.is_empty() && jpeg.len() <= 4 * 1024 * 1024 {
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
            let mut occupied = false;
            while !session.stopped() {
                let start = Instant::now();
                let room = &session.0;
                let guest = room.guest.occupied();
                if occupied != guest {
                    game = pong::Pong::default();
                    occupied = guest;
                }
                if room.host.occupied() {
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
                std::thread::sleep(Duration::from_millis(33).saturating_sub(start.elapsed()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(host_picture.borrow().as_ref(), &[1]);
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
