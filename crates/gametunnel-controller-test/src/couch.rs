//! Lokal ausgewähltes Spielfenster, ein abtrennbares Gast-Gamepad.
use crate::{assets, capture, controller::Controller, limits::GuestPad, platform};
use anyhow::{Context, Result, ensure};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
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

#[derive(PartialEq, Eq)]
pub(crate) struct GameWindow {
    handle: usize,
    pid: u32,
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

    fn visible(hwnd: HWND) -> bool {
        let mut cloaked = 0u32;
        // SAFETY: DWM schreibt nur den angegebenen DWORD-Puffer. Alle
        // Abfragen sind lesend. Bei jedem Fehler bleibt das Fenster gesperrt.
        unsafe {
            hwnd != GetDesktopWindow()
                && hwnd != GetShellWindow()
                && IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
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

    pub(crate) fn foreground(&self) -> Result<bool> {
        let hwnd = self.hwnd();
        ensure!(
            Self::read(hwnd).as_ref() == Some(self),
            "Das gewählte Fenster wurde geschlossen oder umbenannt. Wähle es erneut aus."
        );
        // SAFETY: Vergleicht nur die Kennung des aktuellen Vordergrundfensters.
        Ok(unsafe { GetForegroundWindow() } == hwnd && Self::visible(hwnd))
    }
}

/// Nur sichtbare Hauptfenster anderer Anwendungen auf dem aktuellen Desktop.
pub fn windows() -> Result<Vec<(u64, String)>> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: EnumWindows ruft synchron auf diesem Thread auf. Der
        // Aufrufer behält die Liste bis zur Rückkehr exklusiv für uns.
        let list = unsafe { &mut *(data as *mut Vec<GameWindow>) };
        if list.len() < 128
            && GameWindow::visible(hwnd)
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
    Ok(picks.iter().map(|(id, w)| (*id, w.title.clone())).collect())
}

fn selected(id: u64) -> Result<GameWindow> {
    let mut picks = PICKS
        .lock()
        .map_err(|_| anyhow::anyhow!("Fensterauswahl ist nicht verfügbar."))?;
    let i = picks
        .iter()
        .position(|(key, _)| *key == id)
        .context("Bitte das Spielfenster neu auswählen.")?;
    let selected = picks.swap_remove(i).1;
    picks.clear();
    Ok(selected)
}

/// Blockierend auf eigenem Thread nach lokaler Zustimmung starten.
/// Ein fehlender Wert beendet die Sitzung. Der Aufrufer verwirft veraltete
/// Eingaben und liefert bei Gast-Trennung oder Timeout eine Neutralstellung.
pub fn run_window(
    id: u64,
    input: impl Fn() -> Option<(u16, i16, i16)> + Send + Sync + 'static,
    frame: impl Fn(Vec<u8>) + Send + Sync + 'static,
    status: impl Fn(String) + Send + Sync + 'static,
) -> Result<()> {
    ensure!(
        !platform::elevated(),
        "Bitte GameTunnel ohne Administratorrechte starten."
    );
    ensure!(
        platform::driver_present()?,
        "Der Treiber usbip-win2 fehlt. Prüfe die Installation und starte Windows neu."
    );
    let game = selected(id)?;
    let active = || input().is_some();
    if !active() {
        return Ok(());
    }
    game.foreground()?;
    status("VIIPER wird geladen und geprüft …".into());
    let dir = tempfile::Builder::new().prefix("GameTunnel-").tempdir()?;
    let exe = assets::fetch_controller(dir.path(), active)?;
    if !active() {
        return Ok(());
    }
    game.foreground()?;
    status("Der zweite Controller wird geprüft …".into());
    let before = platform::slots();
    ensure!(
        before.contains(&None),
        "Alle vier Xbox-Plätze sind belegt. Trenne einen Controller und versuche es erneut."
    );
    let mut pad = Controller::connect(&exe, dir.path(), active)?;
    let slot = pad.verify(before, active)?;
    status("Controller bereit. Wechsle jetzt ins Spielfenster.".into());

    // Die Bildkodierung darf das rechtzeitige Loslassen der Tasten nicht blockieren.
    let ready = AtomicBool::new(false);
    thread::scope(|scope| {
        let (stop, stopped) = mpsc::channel();
        let video = scope.spawn(|| capture::stream(&game, stopped, &ready, frame, status));
        let mut guard = GuestPad::default();
        while !video.is_finished() {
            let Some(values) = input() else {
                break;
            };
            let focused = game.foreground()?;
            if !focused {
                ready.store(false, Ordering::Release);
            }
            pad.send(guard.filter(focused && ready.load(Ordering::Acquire), values))?;
            ensure!(
                platform::slots()[slot].is_some(),
                "Der virtuelle Controller wurde getrennt."
            );
            thread::sleep(Duration::from_millis(10));
        }
        drop(stop);
        drop(pad);
        video
            .join()
            .map_err(|_| anyhow::anyhow!("Die Fensteraufnahme ist abgebrochen."))?
    })
}
