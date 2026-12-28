//! Lokal ausgewähltes Spielfenster mit einem abtrennbaren Gamepad pro Gast.
use crate::{
    assets, capture, controller::Hub, controls::GamepadInput, crop::Split, limits::GuestPad,
    pacing::Timing, platform,
};
use anyhow::{Context, Result, ensure};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::{thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetDesktopWindow, GetForegroundWindow, GetShellWindow,
        GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, WS_EX_TOOLWINDOW,
    },
};

// Die Oberfläche erhält nur eine laufende Nummer aus der letzten Auswahl.
// Kein vom Gast oder aus dem UI eingespeister roher HWND wird geöffnet.
static PICKS: Mutex<Vec<(u64, GameWindow)>> = Mutex::new(Vec::new());
static NEXT: AtomicU64 = AtomicU64::new(1);

// Minimieren ist ein vorübergehender Zustand und kein Teil der Fensteridentität.
#[derive(Debug, PartialEq, Eq)]
enum WindowState {
    Blocked,
    Minimized,
    Visible,
}

impl WindowState {
    fn classify(selectable: bool, minimized: bool) -> Self {
        match (selectable, minimized) {
            (false, _) => Self::Blocked,
            (true, true) => Self::Minimized,
            (true, false) => Self::Visible,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct GameWindow {
    handle: usize,
    pub(crate) pid: u32,
    thread: u32,
    title: String,
}

impl GameWindow {
    fn read(hwnd: HWND) -> Option<Self> {
        let mut pid = 0;
        // SAFETY: HWND ist eine Betriebssystemkennung. Ungültige Kennungen
        // liefern keinen Thread. Die Ausgabepuffer leben bis zur Rückkehr.
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if thread == 0 || pid == 0 || pid == std::process::id() {
            return None;
        }
        let mut name = [0u16; 258];
        // SAFETY: Bei fremden Prozessen liest GetWindowTextW den Titel ohne
        // Nachricht an die Anwendung. Die Länge zählt UTF-16-Codeeinheiten.
        let n = unsafe { GetWindowTextW(hwnd, name.as_mut_ptr(), name.len() as i32) } as usize;
        if n == 0 || n >= name.len() - 1 {
            return None;
        }
        let title = String::from_utf16(&name[..n]).ok()?;
        if title.trim().is_empty() || title.chars().any(char::is_control) {
            return None;
        }
        Some(Self {
            handle: hwnd as usize,
            pid,
            thread,
            title,
        })
    }

    pub(crate) fn hwnd(&self) -> HWND {
        self.handle as HWND
    }

    fn selectable(hwnd: HWND) -> bool {
        let mut cloaked = 0u32;
        // SAFETY: DWM schreibt nur den angegebenen DWORD-Puffer. Alle
        // Abfragen sind lesend. Bei jedem Fehler bleibt das Fenster gesperrt.
        unsafe {
            hwnd != GetDesktopWindow()
                && hwnd != GetShellWindow()
                && IsWindowVisible(hwnd) != 0
                && GetWindow(hwnd, GW_OWNER).is_null()
                && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
                && DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED as u32,
                    (&raw mut cloaked).cast(),
                    size_of_val(&cloaked) as u32,
                ) >= 0
                && cloaked == 0
        }
    }

    fn minimized(&self) -> bool {
        // SAFETY: Windows prüft die Fensterkennung, ohne sie zu verändern.
        unsafe { IsIconic(self.hwnd()) != 0 }
    }

    fn state(&self) -> Result<WindowState> {
        let hwnd = self.hwnd();
        ensure!(
            Self::read(hwnd).as_ref() == Some(self),
            "Das gewählte Fenster wurde geschlossen oder umbenannt. Wähle es erneut aus."
        );
        Ok(WindowState::classify(
            Self::selectable(hwnd),
            self.minimized(),
        ))
    }

    pub(crate) fn visible_selection(&self) -> Result<bool> {
        Ok(self.state()? == WindowState::Visible)
    }

    pub(crate) fn foreground(&self) -> Result<bool> {
        // SAFETY: Vergleicht nur die Kennung des aktuellen Vordergrundfensters.
        Ok(self.visible_selection()? && unsafe { GetForegroundWindow() } == self.hwnd())
    }
}

/// Hauptfenster anderer Anwendungen auf dem aktuellen Desktop, auch minimierte.
pub fn windows() -> Result<Vec<(u64, String, bool)>> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: EnumWindows ruft synchron auf diesem Thread auf. Der
        // Aufrufer behält die Liste bis zur Rückkehr exklusiv für uns.
        let list = unsafe { &mut *(data as *mut Vec<GameWindow>) };
        if list.len() < 128
            && GameWindow::selectable(hwnd)
            && let Some(game) = GameWindow::read(hwnd)
        {
            list.push(game);
        }
        1
    }
    let mut list = Vec::<GameWindow>::new();
    // SAFETY: Der Zeiger bleibt für alle synchronen Aufrufe von collect gültig.
    ensure!(
        unsafe { EnumWindows(Some(collect), (&raw mut list) as LPARAM) } != 0,
        "Windows konnte die Spielfenster nicht auflisten."
    );
    let mut picks = PICKS
        .lock()
        .map_err(|_| anyhow::anyhow!("Fensterauswahl ist nicht verfügbar."))?;
    picks.clear();
    picks.extend(
        list.into_iter()
            .map(|w| (NEXT.fetch_add(1, Ordering::Relaxed), w)),
    );
    Ok(picks
        .iter()
        .map(|(id, w)| (*id, w.title.clone(), w.minimized()))
        .collect())
}

fn selected(id: u64, consume: bool) -> Result<GameWindow> {
    let mut picks = PICKS
        .lock()
        .map_err(|_| anyhow::anyhow!("Fensterauswahl ist nicht verfügbar."))?;
    let i = picks
        .iter()
        .position(|(key, _)| *key == id)
        .context("Bitte das Spielfenster neu auswählen.")?;
    let selected = picks[i].1.clone();
    ensure!(
        selected.state()? != WindowState::Blocked,
        "Bitte das Spielfenster auf diesem Desktop erneut auswählen."
    );
    if consume {
        picks.clear();
    }
    Ok(selected)
}

/// Prüft die Auswahl, ohne das Fenster zu aktivieren oder die Kennung weiterzugeben.
pub fn validate_window(id: u64) -> Result<()> {
    selected(id, false).map(|_| ())
}

/// Ein einzelnes Bild an den Host, ohne Controller oder Spielstart. Die
/// Auswahl bleibt gültig, auch wenn GameTunnel im Vordergrund ist.
pub fn preview_window(id: u64) -> Result<(Vec<u8>, u32, u32)> {
    ensure!(
        !platform::elevated(),
        "Bitte GameTunnel ohne Administratorrechte starten."
    );
    let game = selected(id, false)?;
    ensure!(
        game.visible_selection()?,
        "Das Spiel ist minimiert. Öffne es im Fenstermodus und starte die Vorschau erneut."
    );
    thread::spawn(move || capture::preview(&game))
        .join()
        .map_err(|_| anyhow::anyhow!("Die Vorschau ist abgebrochen."))?
}

pub(crate) type CurrentGeneration = std::sync::Arc<dyn Fn() -> Option<u64> + Send + Sync>;

/// Ausgabe nach der lokalen Bestätigung. Nur aktive Plätze benötigen ein Bild.
pub struct StreamOutput {
    /// Nur explizit bestätigte Gäste, in Platzreihenfolge ab Spieler 2.
    pub full_window: Vec<bool>,
    /// Keine Aufnahme in der Pause. Beim Fortsetzen beginnt eine neue Generation.
    pub generation: CurrentGeneration,
    /// Für die gesamte Aufnahme. Der Host kann die Bildrate live ändern.
    pub frame_interval: Box<dyn Fn() -> Duration + Send + Sync>,
    pub height: Box<dyn Fn(usize) -> Option<u32> + Send + Sync>,
    pub frame: Box<dyn Fn(usize, Vec<u8>) + Send + Sync>,
    /// Einmal pro Sekunde, für die Stream-Statistik.
    pub timing: Box<dyn Fn(Timing) + Send + Sync>,
    pub sound: Option<Box<dyn Fn(Vec<i16>) + Send + Sync>>,
}

/// Blockierend auf eigenem Thread nach lokaler Zustimmung starten.
/// Ein fehlender Wert beendet die Sitzung. Der Aufrufer verwirft veraltete
/// Eingaben und liefert bei Gast-Trennung oder Timeout eine Neutralstellung.
pub fn run_window(
    id: u64,
    input: impl Fn() -> Option<GamepadInput> + Send + Sync + 'static,
    output: StreamOutput,
    status: impl Fn(String) + Send + Sync + 'static,
) -> Result<()> {
    play(id, None, move |_| input(), output, status)
}

/// Die Ausschnitte in Originalpixeln gehören ausschließlich den Gästen.
/// Der erste Eintrag gehört zum Gast mit Platznummer 1 im Protokoll.
pub fn run_split(
    id: u64,
    size: (u32, u32),
    regions: Vec<Option<[u16; 4]>>,
    input: impl Fn(usize) -> Option<GamepadInput> + Send + Sync + 'static,
    output: StreamOutput,
    status: impl Fn(String) + Send + Sync + 'static,
) -> Result<()> {
    let split = Split::new(size, regions, &output.full_window)?;
    play(id, Some(split), input, output, status)
}

fn play(
    id: u64,
    split: Option<Split>,
    input: impl Fn(usize) -> Option<GamepadInput>,
    mut output: StreamOutput,
    status: impl Fn(String) + Send,
) -> Result<()> {
    ensure!(
        !platform::elevated(),
        "Bitte GameTunnel ohne Administratorrechte starten."
    );
    ensure!(
        platform::driver_present()?,
        "Der Treiber usbip-win2 fehlt. Prüfe die Installation und starte Windows neu."
    );
    let game = selected(id, true)?;
    let count = split.as_ref().map_or(1, Split::guests);
    let active = || (1..=count).all(|seat| input(seat).is_some());
    if !active() {
        return Ok(());
    }
    ensure!(
        platform::slots().iter().filter(|s| s.is_none()).count() >= count,
        "Für die Gäste fehlen freie Xbox-Plätze. Trenne ungenutzte Controller."
    );
    status("VIIPER wird geladen und geprüft …".into());
    let dir = tempfile::Builder::new().prefix("GameTunnel-").tempdir()?;
    let exe = assets::fetch_controller(dir.path(), active)?;
    if !active() {
        return Ok(());
    }
    game.foreground()?;
    let hub = Hub::connect(&exe, dir.path(), active)?;
    let mut pads = Vec::with_capacity(count);
    for seat in 1..=count {
        if !active() {
            return Ok(());
        }
        status(format!(
            "Controller für Spieler {} wird geprüft …",
            seat + 1
        ));
        let before = platform::slots();
        ensure!(
            before.contains(&None),
            "Alle Xbox-Plätze sind belegt. Trenne ungenutzte Controller."
        );
        let mut pad = hub.attach()?;
        let slot = pad.verify(before, active)?;
        ensure!(
            pads.iter().all(|(_, existing, _)| *existing != slot),
            "Ein Xbox-Platz ist doppelt belegt."
        );
        pads.push((pad, slot, GuestPad::default()));
    }
    if !active() {
        return Ok(());
    }
    status("Controller bereit. Wechsle mit Alt+Tab ins Spiel.".into());
    let requested = output.sound.is_some();
    let audio = output.sound.take().and_then(|emit| {
        crate::audio::start_game_audio(game.clone(), output.generation.clone(), emit).ok()
    });

    let status = move |mut text: String| {
        if requested && audio.as_ref().is_none_or(|guard| guard.is_finished()) {
            text.push_str(" Spielton auf diesem PC nicht verfügbar.");
        }
        status(text);
    };

    // Die Bildkodierung darf das rechtzeitige Loslassen der Tasten nicht blockieren.
    let gate = capture::CaptureGate::default();
    thread::scope(|scope| {
        let (stop, stopped) = mpsc::channel();
        let video =
            scope.spawn(|| capture::stream(&game, stopped, &gate, &output, status, split.as_ref()));
        'playing: while !video.is_finished() {
            let focused = game.foreground()? && (output.generation)().is_some();
            if !focused {
                gate.pause();
            }
            let slots = platform::slots();
            for (index, (pad, slot, guard)) in pads.iter_mut().enumerate() {
                let Some(values) = input(index + 1) else {
                    break 'playing;
                };
                ensure!(
                    slots[*slot].is_some(),
                    "Ein virtueller Controller wurde getrennt."
                );
                pad.send(guard.filter(focused && gate.ready(), values))?;
            }
            thread::sleep(Duration::from_millis(5));
        }
        drop(stop);
        drop(pads);
        video
            .join()
            .map_err(|_| anyhow::anyhow!("Die Fensteraufnahme ist abgebrochen."))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimized_game_can_be_chosen_but_cannot_be_streamed() {
        assert_eq!(WindowState::classify(true, true), WindowState::Minimized);
        assert_eq!(WindowState::classify(true, false), WindowState::Visible);
        for iconic in [true, false] {
            assert_eq!(WindowState::classify(false, iconic), WindowState::Blocked);
        }
    }
}
