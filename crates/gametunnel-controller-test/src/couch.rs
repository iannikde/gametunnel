//! Lokal ausgewähltes Spielfenster mit einem abtrennbaren Gamepad pro Gast.
use crate::{
    assets, capture, controller::Hub, controls::GamepadInput, crop::Split, limits::GuestPad,
    platform,
};
use anyhow::{Context, Result, ensure};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::{
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumWindows, GW_OWNER, GWL_EXSTYLE, GetDesktopWindow, GetForegroundWindow, GetShellWindow,
        GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WS_EX_TOOLWINDOW,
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

fn our_window(hwnd: HWND) -> bool {
    let mut pid = 0;
    // SAFETY: Reine Abfrage. Bei ungültigem Fenster bleibt die PID null.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid == std::process::id()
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

    /// Nur bei expliziter Vorschau oder beim Start einmalig wiederherstellen.
    /// Wer in der Zwischenzeit zu einem anderen Programm wechselt, behält den Fokus.
    fn restore(&self) -> Result<Option<HWND>> {
        // SAFETY: Ein Vergleichswert, kein Zugriff auf den fremden Prozess.
        let previous = unsafe { GetForegroundWindow() };
        if !our_window(previous) || self.state()? != WindowState::Minimized {
            return Ok(None);
        }
        let message = "Das Spiel bleibt minimiert. Wechsle mit Alt+Tab ins Spiel oder wähle den randlosen Fenstermodus.";
        // SAFETY: Nur an das soeben erneut identifizierte Spielfenster. Der
        // asynchrone Aufruf wartet nicht auf die Nachrichtenschleife des Spiels.
        ensure!(
            unsafe { ShowWindowAsync(self.hwnd(), SW_RESTORE) } != 0,
            message
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while !self.visible_selection()? {
            ensure!(Instant::now() < deadline, message);
            thread::sleep(Duration::from_millis(40));
        }
        Ok(Some(previous))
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

/// Nur für den lokalen Anzeigecode. Die Kennung darf nie an Gäste gelangen.
pub fn selected_handle(id: u64) -> Result<usize> {
    Ok(selected(id, false)?.handle)
}

/// Ein einzelnes Bild an den Host, ohne Controller oder Spielstart. Die
/// Auswahl bleibt gültig, auch wenn GameTunnel im Vordergrund ist.
pub fn preview_window(id: u64) -> Result<(Vec<u8>, u32, u32)> {
    ensure!(
        !platform::elevated(),
        "Bitte GameTunnel ohne Administratorrechte starten."
    );
    let game = selected(id, false)?;
    thread::spawn(move || {
        let previous = game.restore()?;
        let result = capture::preview(&game);
        if let Some(window) = previous
            && our_window(window)
            && game.foreground().unwrap_or(false)
        {
            // SAFETY: Nur zur eigenen App zurückkehren, wenn die einmalige
            // Wiederherstellung das Spiel tatsächlich in den Vordergrund brachte.
            unsafe { SetForegroundWindow(window) };
        }
        result
    })
    .join()
    .map_err(|_| anyhow::anyhow!("Die Vorschau ist abgebrochen."))?
}

/// Ausgabe nach der lokalen Bestätigung. Nur aktive Plätze benötigen ein Bild.
pub struct StreamOutput {
    /// Nur explizit bestätigte Gäste, in Platzreihenfolge ab Spieler 2.
    pub full_window: Vec<bool>,
    pub height: Box<dyn Fn(usize) -> Option<u32> + Send + Sync>,
    pub frame: Box<dyn Fn(usize, Vec<u8>) + Send + Sync>,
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
    play(id, None, move |_| input(), output, status, None)
}

/// Die Regionen beziehen sich auf das Originalfenster in Pixeln. Platz 0
/// bleibt lokal, nur Plätze ab 1 erhalten ein eigenes komprimiertes Bild.
pub fn run_split(
    id: u64,
    size: (u32, u32),
    regions: Vec<[u16; 4]>,
    input: impl Fn(usize) -> Option<GamepadInput> + Send + Sync + 'static,
    output: StreamOutput,
    status: impl Fn(String) + Send + Sync + 'static,
    host: Option<impl Fn(&[u8]) -> bool + Send + Sync + 'static>,
) -> Result<()> {
    let split = Split::new(size, regions)?;
    play(
        id,
        Some(split),
        input,
        output,
        status,
        host.as_ref().map(|view| view as &capture::HostView),
    )
}

fn play(
    id: u64,
    split: Option<Split>,
    input: impl Fn(usize) -> Option<GamepadInput>,
    mut output: StreamOutput,
    status: impl Fn(String) + Send,
    host: Option<&capture::HostView>,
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
    game.restore()?;
    let requested = output.sound.is_some();
    let audio = output
        .sound
        .take()
        .and_then(|emit| crate::audio::start_game_audio(game.clone(), emit).ok());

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
        let video = scope.spawn(|| {
            capture::stream(&game, stopped, &gate, &output, status, split.as_ref(), host)
        });
        'playing: while !video.is_finished() {
            let focused = game.foreground()?;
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
