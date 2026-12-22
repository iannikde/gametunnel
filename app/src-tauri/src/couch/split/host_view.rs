//! Der lokale Platz wird auf dem Spielmonitor vergrößert. Die Ansicht nimmt
//! weder den Fokus noch Mausklicks an. Der Gast bekommt ausschließlich den
//! getrennten, vor dem Kodieren zugeschnittenen Bildstrom.

use std::{
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, GetDC, GetMonitorInfoW, HALFTONE,
        MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ReleaseDC, SRCCOPY,
        SetBrushOrgEx, SetStretchBltMode, StretchDIBits, UpdateWindow,
    },
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, HWND_TOPMOST,
        LWA_ALPHA, MSG, PM_REMOVE, PeekMessageW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        SetLayeredWindowAttributes, SetWindowPos, ShowWindow, WM_QUIT, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
    },
};

use super::fit;

const ERROR: &str = "Die eigene Ansicht ist nicht verfügbar. Versuche es ohne Vergrößerung.";
const MAX_AGE: Duration = Duration::from_millis(450);
type Frame = (Instant, Vec<u8>);

pub(super) struct View {
    sender: SyncSender<Frame>,
}

impl View {
    pub fn open(handle: usize, width: u16, height: u16) -> Result<Self, String> {
        let (sender, frames) = mpsc::sync_channel(1);
        let (ready, result) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("split-view".into())
            .spawn(move || {
                let Some(window) = Window::create() else {
                    return;
                };
                let _ = ready.send(());
                window.run(handle as HWND, width, height, frames);
            })
            .map_err(|_| ERROR)?;
        result
            .recv_timeout(Duration::from_secs(3))
            .map_err(|_| ERROR)?;
        Ok(Self { sender })
    }

    pub fn send(&self, pixels: &[u8]) -> bool {
        // Das Spiel wartet nie auf die Darstellung. Bei Überlast höchstens ein Bild puffern.
        !matches!(
            self.sender.try_send((Instant::now(), pixels.to_vec())),
            Err(TrySendError::Disconnected(_))
        )
    }
}

/// Das native Fenster wird ausschließlich auf seinem Eigentümerthread benutzt.
struct Window(HWND);

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Auf dem erzeugenden Thread, nach der letzten Zeichnung.
        unsafe { DestroyWindow(self.0) };
    }
}

impl Window {
    fn create() -> Option<Self> {
        let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        // Win32-Standardklasse mit schwarzem Hintergrund für die Ränder.
        const SS_BLACKRECT: u32 = 4;
        // SAFETY: Systemklasse, statischer nullterminierter Name, keine fremden Zeiger.
        let handle = unsafe {
            CreateWindowExW(
                style,
                windows_sys::w!("STATIC"),
                null(),
                WS_POPUP | SS_BLACKRECT,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if handle.is_null() {
            return None;
        }
        let window = Self(handle);
        // SAFETY: Eigenes Fenster. Mit WS_EX_TRANSPARENT gehen Klicks an das Spiel.
        (unsafe { SetLayeredWindowAttributes(handle, 0, 255, LWA_ALPHA) } != 0).then_some(window)
    }

    fn run(&self, game: HWND, width: u16, height: u16, frames: Receiver<Frame>) {
        let mut visible = None;
        let mut last = Instant::now();
        loop {
            let mut msg = MSG::default();
            // SAFETY: Nur Nachrichten dieses Threads, gültiger lokaler MSG-Puffer.
            while unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if msg.message == WM_QUIT {
                    return;
                }
                // SAFETY: Unveränderte Nachricht der eigenen Warteschlange.
                unsafe { DispatchMessageW(&msg) };
            }
            let frame = match frames.recv_timeout(Duration::from_millis(16)) {
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => None,
                Ok((time, pixels)) => {
                    last = time;
                    Some(pixels)
                }
            };
            // SAFETY: Reiner Vergleich mit dem zuvor lokal geprüften Spielfenster.
            if unsafe { GetForegroundWindow() } != game || last.elapsed() > MAX_AGE {
                if visible.take().is_some() {
                    // SAFETY: Nur das eigene Overlay ausblenden.
                    unsafe { ShowWindow(self.0, SW_HIDE) };
                }
                continue;
            }
            let Some(pixels) = frame else { continue };
            let Some(bounds) = monitor(game) else { return };
            let [x, y, w, h] = bounds;
            if visible != Some(bounds) {
                // SAFETY: Gültige Monitorgröße, das Spiel behält den Fokus.
                if unsafe {
                    SetWindowPos(
                        self.0,
                        HWND_TOPMOST,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )
                } == 0
                {
                    return;
                }
                // SAFETY: Hintergrund vor der ersten Darstellung zeichnen.
                unsafe { UpdateWindow(self.0) };
                visible = Some(bounds);
            }
            if !self.draw(width, height, w, h, &pixels) {
                return;
            }
        }
    }

    fn draw(&self, width: u16, height: u16, w: i32, h: i32, pixels: &[u8]) -> bool {
        if pixels.len() != usize::from(width) * usize::from(height) * 4 {
            return false;
        }
        let (sw, sh) = (i32::from(width), i32::from(height));
        let [x, y, dw, dh] = fit(sw, sh, w, h);
        let bitmap = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw,
                biHeight: -sh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: Genau vier Bytes pro Pixel, dicht gepacktes BGRA von oben nach unten.
        // Der Puffer lebt bis zur Rückkehr. DC nur auf diesem Thread verwenden und freigeben.
        unsafe {
            let dc = GetDC(self.0);
            if dc.is_null() {
                return false;
            }
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, null_mut());
            let lines = StretchDIBits(
                dc,
                x,
                y,
                dw,
                dh,
                0,
                0,
                sw,
                sh,
                pixels.as_ptr().cast(),
                &bitmap,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(self.0, dc);
            lines > 0
        }
    }
}

fn monitor(game: HWND) -> Option<[i32; 4]> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: Win32 prüft die Fensterkennung, MONITORINFO besitzt die angegebene Größe.
    unsafe {
        let monitor = MonitorFromWindow(game, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() || GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
    }
    let rect = info.rcMonitor;
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    (width > 0 && height > 0).then_some([rect.left, rect.top, width, height])
}
