//! Das EXE-Setup und die App nutzen dieselbe geprüfte Installationsroutine.

use crate::{commands::CommandError, state::AppState};
use tauri::State;

#[derive(serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
#[cfg_attr(
    not(all(windows, target_arch = "x86_64")),
    expect(dead_code, reason = "Nur der Windows-Treiber meldet einen Erfolg")
)]
pub enum DriverResult {
    Ready,
    Restart,
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn install() -> Result<DriverResult, CommandError> {
    use gametunnel_controller_test::{DriverStatus, install_driver};
    match install_driver().map_err(|e| CommandError::failed(e.to_string()))? {
        DriverStatus::Ready => Ok(DriverResult::Ready),
        DriverStatus::Restart => Ok(DriverResult::Restart),
        DriverStatus::Missing => Err(CommandError::failed(
            "Der Controller-Treiber fehlt weiterhin.",
        )),
    }
}

#[tauri::command]
pub async fn couch_install_driver(
    state: State<'_, AppState>,
) -> Result<DriverResult, CommandError> {
    if state.is_quitting() {
        return Err(CommandError::failed("GameTunnel wird gerade beendet."));
    }
    // Installation und Update dürfen sich auch bei einem zweiten Klick nicht überholen.
    let _guard = state.update.try_lock().map_err(|_| {
        CommandError::failed("Eine Einrichtung oder Update-Prüfung läuft bereits. Warte kurz.")
    })?;
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        tauri::async_runtime::spawn_blocking(install)
            .await
            .map_err(|_| CommandError::failed("Die Einrichtung wurde unterbrochen."))?
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    Err(CommandError::invalid(
        "Für Couch-Koop mit Spielfenster brauchst du Windows 11 x64.",
    ))
}

#[cfg(any(windows, test))]
#[derive(Debug, PartialEq, Eq)]
enum Action {
    Check,
    Install,
}

#[cfg(any(windows, test))]
fn action(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<Action> {
    let arg = args.next()?;
    if args.next().is_some() {
        return None;
    }
    match arg.to_str()? {
        "--check-couch-driver" => Some(Action::Check),
        "--install-couch-driver" => Some(Action::Install),
        _ => None,
    }
}

/// Nur die beiden festen Aufrufe des Installers. Keine URL, kein Dateiname,
/// keine Weitergabe von Argumenten an einen Prozess mit erhöhten Rechten.
/// Die Prüfung startet weder die App noch die Netzwerkdienste.
#[cfg(windows)]
pub(crate) fn installer(args: impl Iterator<Item = std::ffi::OsString>) -> Option<i32> {
    let request = action(args)?;
    #[cfg(target_arch = "x86_64")]
    {
        use gametunnel_controller_test::{DriverStatus, driver_status};
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
        if request == Action::Check {
            return Some(match driver_status() {
                Ok(DriverStatus::Missing) => 10,
                Ok(DriverStatus::Ready) => 0,
                Ok(DriverStatus::Restart) => 3010,
                Err(_) => 1,
            });
        }
        Some(match install() {
            Ok(DriverResult::Ready) => 0,
            Ok(DriverResult::Restart) => 3010,
            Err(error) => {
                let text: Vec<u16> = format!(
                    "{}\n\nGameTunnel ist installiert. Du kannst die Einrichtung unter Couch-Koop wiederholen.",
                    error.message
                )
                .encode_utf16()
                .chain([0])
                .collect();
                // SAFETY: Beide Zeichenketten bleiben während des Dialogs gültig.
                unsafe {
                    MessageBoxW(
                        std::ptr::null_mut(),
                        text.as_ptr(),
                        windows_sys::w!("GameTunnel – Couch-Koop"),
                        MB_OK | MB_ICONWARNING,
                    );
                }
                1
            }
        })
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = request;
        Some(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_exact_installer_argument_is_accepted() {
        let parse = |args: &[&str]| action(args.iter().map(std::ffi::OsString::from));
        assert_eq!(parse(&["--check-couch-driver"]), Some(Action::Check));
        assert_eq!(parse(&["--install-couch-driver"]), Some(Action::Install));
        assert_eq!(parse(&[]), None);
        assert_eq!(parse(&["gametunnel://join/--install-couch-driver"]), None);
        assert_eq!(parse(&["--install-couch-driver", "test.exe"]), None);
        assert_eq!(parse(&["--install-couch-driver=1"]), None);
    }
}
