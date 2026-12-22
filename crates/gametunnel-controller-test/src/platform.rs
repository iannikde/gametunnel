//! Windows-APIs für den lokalen Test.
use crate::controls::{Sample, Slots};
use anyhow::{Result, bail, ensure};
use std::ffi::OsString;
use std::io;
use std::os::windows::{
    ffi::OsStringExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::{
        CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW, CR_SUCCESS,
    },
    System::{JobObjects::*, SystemInformation::GetSystemDirectoryW},
    UI::{
        Input::{
            KeyboardAndMouse::GetAsyncKeyState,
            XboxController::{XINPUT_STATE, XInputGetState},
        },
        Shell::{IsUserAnAdmin, ShellExecuteW},
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SW_SHOWNORMAL},
    },
};
use windows_sys::core::{GUID, w};

pub fn system_dir() -> Result<PathBuf> {
    let mut buffer = [0; 512];
    // SAFETY: Der Puffer ist für die angegebene Anzahl UTF-16-Codeeinheiten gültig.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    ensure!(
        len > 0 && len < buffer.len(),
        "Windows-Systemordner nicht gefunden."
    );
    Ok(OsString::from_wide(&buffer[..len]).into())
}

pub fn driver_present() -> Result<bool> {
    // Schnittstellenklasse des virtuellen USB-Hostcontrollers aus usbip-win2.
    let guid = GUID::from_u128(0xb4030c06_dc5f_4fcc_87eb_e5515a0935c0);
    let mut len = 0;
    // SAFETY: Gültiger Ausgabeparameter, null wählt alle Geräte dieser Klasse.
    let code = unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &guid,
            null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    ensure!(
        code == CR_SUCCESS,
        "Windows konnte den USB/IP-Treiber nicht prüfen ({code})."
    );
    Ok(len > 1)
}

pub fn elevated() -> bool {
    // SAFETY: Abfrage des aktuellen Prozesses ohne Zeigerparameter.
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn driver_page() -> Result<()> {
    // SAFETY: Nur eine konstante HTTPS-Adresse im Standardbrowser öffnen.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            w!("https://github.com/vadimgrn/usbip-win2/releases/tag/v.0.9.8.1"),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    ensure!(
        result as isize > 32,
        "Bitte die oben angegebene Adresse im Browser öffnen."
    );
    Ok(())
}

pub fn focused(pid: u32) -> bool {
    let mut foreground = 0;
    // SAFETY: Ein fehlendes Fenster oder eine fehlgeschlagene Abfrage gibt keine Freigabe.
    unsafe {
        let window = GetForegroundWindow();
        !window.is_null()
            && GetWindowThreadProcessId(window, &mut foreground) != 0
            && foreground == pid
    }
}

pub fn pressed(key: u8) -> bool {
    // SAFETY: Nur der aktuelle Zustand der sechs Spieltasten wird ausgewertet.
    unsafe { GetAsyncKeyState(key.into()) < 0 }
}

pub fn slots() -> Slots {
    std::array::from_fn(|index| {
        let mut state = XINPUT_STATE::default();
        // SAFETY: XInput erlaubt die vier Indizes 0 bis 3 und schreibt die lokale Struktur.
        if unsafe { XInputGetState(index as u32, &mut state) } != 0 {
            return None;
        }
        let pad = state.Gamepad;
        Some(Sample {
            buttons: pad.wButtons,
            lx: pad.sThumbLX,
            ly: pad.sThumbLY,
            rx: pad.sThumbRX,
            ry: pad.sThumbRY,
            lt: pad.bLeftTrigger,
            rt: pad.bRightTrigger,
        })
    })
}

/// Beim Schließen der Konsole oder einem Absturz darf kein Hilfsserver weiterlaufen.
fn guarded_job() -> Result<OwnedHandle> {
    // SAFETY: Kein Name, keine Vererbung. Der neue Handle bekommt genau einen Besitzer.
    let job = unsafe {
        let handle = CreateJobObjectW(null(), null());
        if handle.is_null() {
            bail!(io::Error::last_os_error());
        }
        OwnedHandle::from_raw_handle(handle)
    };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: Typ und Länge passen zur gewählten Informationsklasse.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    Ok(job)
}

/// Beendet nur den für diesen Test gestarteten Kindprozess, auch auf Fehlerpfaden.
pub struct TestProcess(pub Child);

impl Drop for TestProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn launch(command: &mut Command) -> Result<(TestProcess, OwnedHandle)> {
    let job = guarded_job()?;
    let child = TestProcess(command.spawn()?);
    // SAFETY: Beide Handles bleiben für die Dauer des Aufrufs gültig.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.0.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok((child, job))
}
