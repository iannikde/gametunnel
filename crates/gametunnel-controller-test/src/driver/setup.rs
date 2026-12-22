//! Nur das geprüfte Original-Setup läuft nach der Windows-Zustimmung erhöht.
use super::{DriverStatus, PARAMETERS, install};
use crate::{assets, platform};
use anyhow::{Context, Result, bail, ensure};
use std::ffi::OsStr;
use std::os::windows::{
    ffi::OsStrExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::{Component, Path, Prefix};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND,
        ERROR_SUCCESS, GetLastError, WAIT_OBJECT_0,
    },
    System::{
        Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_WOW64_32KEY,
            KEY_WOW64_64KEY, RegCloseKey, RegOpenKeyExW,
        },
        SystemInformation::IMAGE_FILE_MACHINE_AMD64,
        Threading::{
            CreateMutexW, GetCurrentProcess, GetExitCodeProcess, INFINITE, IsWow64Process2,
            WaitForSingleObject,
        },
    },
    UI::{
        Shell::{
            SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
            ShellExecuteExW,
        },
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};
use windows_sys::core::w;

// AppId und Suchorte aus userspace/innosetup/setup.iss von usbip-win2.
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{199505b0-b93d-4521-a8c7-897818e0205a}_is1";

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn registered(root: HKEY, path: &str, view: u32) -> Result<bool> {
    let path = wide(path);
    let mut key = null_mut();
    // SAFETY: Vordefinierter Stammschlüssel, terminierter Unterpfad und gültige Ausgabe.
    match unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_QUERY_VALUE | view, &mut key) } {
        ERROR_SUCCESS => {
            // SAFETY: Genau der von RegOpenKeyExW geöffnete Schlüssel.
            unsafe { RegCloseKey(key) };
            Ok(true)
        }
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(false),
        code => bail!("Windows konnte die Treiberinstallation nicht prüfen ({code})."),
    }
}

pub fn driver_status() -> Result<DriverStatus> {
    if platform::driver_present()? {
        return Ok(DriverStatus::Ready);
    }
    // Kein Downgrade oder Überinstallieren bei bereits vorhandenem Paket.
    // Der Installer sucht auch die 32-Bit- und Benutzerregistrierung.
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            if registered(root, UNINSTALL, view)? {
                return Ok(DriverStatus::Restart);
            }
        }
    }
    for service in [
        r"SYSTEM\CurrentControlSet\Services\usbip2_ude",
        r"SYSTEM\CurrentControlSet\Services\usbip2_filter",
    ] {
        if registered(HKEY_LOCAL_MACHINE, service, 0)? {
            return Ok(DriverStatus::Restart);
        }
    }
    Ok(DriverStatus::Missing)
}

/// Ein benanntes Objekt über die Lebensdauer des Downloads und der Installation
/// verhindert zwischen App und Setup auch sitzungsübergreifend doppelte Starts.
fn exclusive() -> Result<OwnedHandle> {
    // SAFETY: Konstanter Name, keine Handle-Vererbung und keine Besitzübernahme.
    let handle = unsafe { CreateMutexW(null(), 0, w!("Global\\GameTunnel.USBipSetup")) };
    // SAFETY: Letzten Status unmittelbar nach CreateMutexW auf demselben Thread lesen.
    let code = unsafe { GetLastError() };
    ensure!(
        !handle.is_null(),
        "Die Treibereinrichtung ist gerade nicht verfügbar. Prüfe, ob sie bereits läuft."
    );
    // SAFETY: Das neu zurückgegebene Handle wird genau einmal geschlossen.
    let guard = unsafe { OwnedHandle::from_raw_handle(handle) };
    ensure!(
        code != ERROR_ALREADY_EXISTS,
        "Die Treiberinstallation läuft bereits."
    );
    Ok(guard)
}

pub fn install_driver() -> Result<DriverStatus> {
    ensure!(
        !platform::elevated(),
        "Bitte GameTunnel ohne Administratorrechte starten. Windows fragt für den Treiber separat nach."
    );
    let (mut arch, mut native) = (0, 0);
    // SAFETY: Eigener Prozess und zwei getrennte gültige Ausgabefelder.
    let checked = unsafe { IsWow64Process2(GetCurrentProcess(), &mut arch, &mut native) };
    ensure!(
        cfg!(target_arch = "x86_64") && checked != 0 && native == IMAGE_FILE_MACHINE_AMD64,
        "Der angebotene Treiber benötigt einen Windows-PC mit x64-Prozessor."
    );
    let _guard = exclusive()?;
    let dir = tempfile::Builder::new()
        .prefix("gametunnel-usbip-")
        .rand_bytes(16)
        .tempdir()
        .context("Windows konnte keinen temporären Ordner für USBip erstellen.")?;
    ensure!(
        dir.path().is_absolute()
            && matches!(dir.path().components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_))),
        "Für den Treiber wird ein lokaler temporärer Ordner benötigt."
    );
    let _folder = assets::lock_file(dir.path(), true)
        .context("Windows konnte den temporären Ordner für USBip nicht sperren.")?;
    install(
        driver_status,
        || assets::fetch_driver(dir.path()),
        |(path, _file)| run_setup(path),
    )
}

fn run_setup(path: &Path) -> Result<u32> {
    // Eine eigene STA hält die Shell unabhängig vom Tauri-Thread und dessen COM-Modus.
    let process = std::thread::scope(|scope| {
        std::thread::Builder::new()
            .spawn_scoped(scope, || request_elevation(path))
            .context("Die Windows-Bestätigung konnte nicht gestartet werden.")?
            .join()
            .map_err(|_| anyhow::anyhow!("Die Windows-Bestätigung wurde unterbrochen."))?
    })?;
    let mut code = 0;
    // SAFETY: Eindeutig gehaltenes Prozesshandle und gültiges Ausgabefeld. Niemals
    // ein laufendes Treiber-Setup wegen einer Zeitüberschreitung beenden.
    let finished = unsafe {
        WaitForSingleObject(process.as_raw_handle(), INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(process.as_raw_handle(), &mut code) != 0
    };
    ensure!(
        finished,
        "Windows konnte den Abschluss der Treiberinstallation nicht bestätigen."
    );
    Ok(code)
}

fn request_elevation(path: &Path) -> Result<OwnedHandle> {
    let file = wide(path);
    let parameters = wide(PARAMETERS);
    let system = wide(platform::system_dir()?);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: file.as_ptr(),
        lpParameters: parameters.as_ptr(),
        lpDirectory: system.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    // SAFETY: Eigener Thread, keine fremden Zeiger. Alle Strings sind terminiert
    // und leben bis nach dem synchronen Shell-Aufruf. COM immer hier freigeben.
    let error = unsafe {
        ensure!(
            CoInitializeEx(
                null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32
            ) >= 0,
            "Windows konnte die Treiberinstallation nicht vorbereiten."
        );
        let started = ShellExecuteExW(&mut request);
        let error = if started == 0 {
            Some(GetLastError())
        } else {
            None
        };
        CoUninitialize();
        error
    };
    match error {
        Some(ERROR_CANCELLED) => bail!("Die Treiberinstallation wurde abgebrochen."),
        Some(code) => bail!("Windows konnte die Treiberinstallation nicht starten ({code})."),
        None => {
            ensure!(
                !request.hProcess.is_null(),
                "Windows hat keinen Installationsprozess gemeldet."
            );
            // SAFETY: SEE_MASK_NOCLOSEPROCESS überträgt das Prozesshandle an uns.
            Ok(unsafe { OwnedHandle::from_raw_handle(request.hProcess) })
        }
    }
}
