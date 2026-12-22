//! Getrennte, feste Downloads für Treibereinrichtung, Couch-Koop und Hardwaretest.
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Download {
    name: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
}
const VIIPER: Download = Download {
    name: "viiper.exe",
    url: "https://github.com/Alia5/VIIPER/releases/download/v0.10.1/viiper-windows-amd64.exe",
    size: 14_575_432,
    sha256: "813509c17016934e0ed9349c4ff03ab1ad8ba23503aa8c3a9c1b4120f4abdd7f",
};
const DRIVER: Download = Download {
    name: "USBip-0.9.8.1-x64.exe",
    url: "https://github.com/vadimgrn/usbip-win2/releases/download/v.0.9.8.1/USBip-0.9.8.1-x64.exe",
    size: 26_083_632,
    sha256: "38cad6d4432b52d5bb9409d9ad03b72fdffc4ada4cd3a48fbeca1a2752a8518a",
};
const GAME: Download = Download {
    name: "cdogs.zip",
    url: "https://github.com/cxong/cdogs-sdl/releases/download/2.5.0/C-Dogs.SDL-2.5.0-win32.zip",
    size: 34_071_179,
    sha256: "448409739c4409cc188f5342fdcb95aa1beea10c9cb87d3021fc471a47e8e5fc",
};

impl Download {
    fn verify(&self, path: &Path) -> Result<()> {
        self.verify_file(&File::open(path)?)
    }

    fn verify_file(&self, file: &File) -> Result<()> {
        let mut digest = Sha256::new();
        let size = io::copy(&mut file.take(self.size + 1), &mut digest)?;
        ensure!(
            size == self.size && format!("{:x}", digest.finalize()) == self.sha256,
            "Prüfsumme von {} stimmt nicht. Start abgebrochen.",
            self.name
        );
        Ok(())
    }

    fn command(&self, dir: &Path, system: &Path) -> Command {
        let mut command = Command::new(system.join("curl.exe"));
        command
            .current_dir(dir)
            .args([
                "-q",
                "--fail",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "15",
                "--max-time",
                "180",
                "--retry",
                "1",
                "--progress-bar",
                "--max-filesize",
                &self.size.to_string(),
                "--output",
            ])
            .arg(dir.join(self.name))
            .arg(self.url);
        command
    }

    fn fetch(&self, dir: &Path, system: &Path) -> Result<()> {
        let status = self
            .command(dir, system)
            .status()
            .context("Windows-Downloadprogramm curl.exe fehlt")?;
        ensure!(
            status.success(),
            "Download fehlgeschlagen. Prüfe den Internetzugang zu GitHub."
        );
        self.verify(&dir.join(self.name))
    }
}

#[cfg(windows)]
pub(crate) fn fetch_driver(dir: &Path) -> Result<(PathBuf, File)> {
    use std::{os::windows::process::CommandExt, process::Stdio};
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let status = DRIVER
        .command(dir, &crate::platform::system_dir()?)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("Windows konnte den Treiber-Download nicht starten.")?;
    ensure!(
        status.success(),
        "USBip konnte nicht geladen werden. Prüfe den Internetzugang zu GitHub."
    );
    let path = dir.join(DRIVER.name);
    let file = lock_file(&path, false)
        .context("Windows konnte die Treiberdatei nicht zum Prüfen sperren.")?;
    DRIVER.verify_file(&file)?;
    Ok((path, file))
}

/// Ab der Prüfung weder Überschreiben noch Umbenennen erlauben. Verknüpfungen
/// werden direkt geöffnet, damit auch die Prüfung dem Ziel nicht folgen kann.
#[cfg(windows)]
pub(crate) fn lock_file(path: &Path, directory: bool) -> Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let mut options = File::options();
    options.read(true);
    if directory {
        options
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    } else {
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 && meta.is_dir() == directory,
        "Unsicherer Ablageort für den Treiber."
    );
    Ok(file)
}

#[cfg(windows)]
pub fn fetch_controller(dir: &Path, active: impl Fn() -> bool) -> Result<PathBuf> {
    use crate::platform;
    use std::{os::windows::process::CommandExt, process::Stdio};
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let mut command = VIIPER.command(dir, &platform::system_dir()?);
    command
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (mut child, _job) = platform::launch(&mut command)
        .context("Windows konnte den VIIPER-Download nicht starten.")?;
    // Beim Abbruch beendet der Wächter auch einen noch laufenden Download.
    loop {
        ensure!(active(), "Die Sitzung wurde beendet.");
        if let Some(result) = child.0.try_wait()? {
            ensure!(
                result.success(),
                "VIIPER konnte nicht geladen werden. Prüfe den Zugang zu GitHub."
            );
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let path = dir.join(VIIPER.name);
    VIIPER.verify(&path)?;
    Ok(path)
}

pub struct Tools {
    pub viiper: PathBuf,
    pub game: PathBuf,
}

impl Tools {
    // Relativ zum Arbeitsordner bin. So bekommt das Spiel auch bei Umlauten
    // im Windows-Benutzernamen ein reines ASCII-Argument.
    pub const MISSION: &str = "../missions/doom.cdogscpn";

    pub fn prepare(dir: &Path, system: &Path) -> Result<Self> {
        println!("1/3  Lade und prüfe VIIPER 0.10.1 ...");
        VIIPER.fetch(dir, system)?;
        println!("2/3  Lade und prüfe C-Dogs SDL 2.5.0 ...");
        GAME.fetch(dir, system)?;
        Self::unpack(dir, &system.join("tar.exe"))
    }

    fn unpack(dir: &Path, tar: &Path) -> Result<Self> {
        let status = Command::new(tar)
            .current_dir(dir)
            .args(["-xf", GAME.name])
            .status()
            .context("Windows-Entpacker tar.exe fehlt")?;
        ensure!(status.success(), "C-Dogs SDL konnte nicht entpackt werden.");
        let root = dir.join("C-Dogs.SDL-2.5.0-win32");
        let game = root.join("bin/cdogs-sdl.exe");
        let mission = root.join("bin").join(Self::MISSION);
        ensure!(
            game.is_file() && mission.join("campaign.json").is_file(),
            "Spiel oder Kampagne fehlt."
        );
        Ok(Self {
            viiper: dir.join(VIIPER.name),
            game,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn pinned_setup_cannot_be_replaced_during_verification_or_installation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let _dir_lock = lock_file(dir.path(), true)?;
        let path = dir.path().join("test.bin");
        std::fs::write(&path, "abc")?;
        let file = lock_file(&path, false)?;
        assert!(std::fs::write(&path, "def").is_err());
        assert!(std::fs::rename(&path, dir.path().join("moved")).is_err());
        assert!(std::fs::remove_file(&path).is_err());
        assert_eq!(std::fs::read(&path)?, b"abc");
        drop(file);
        std::fs::write(&path, "def")?;
        Ok(())
    }

    #[test]
    fn driver_only_uses_the_pinned_x64_release() {
        let dir = Path::new("tmp");
        let command = DRIVER.command(dir, Path::new("system"));
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args[0], "-q");
        assert_eq!(args[args.len() - 2], dir.join("USBip-0.9.8.1-x64.exe"));
        assert_eq!(
            args[args.len() - 1],
            "https://github.com/vadimgrn/usbip-win2/releases/download/v.0.9.8.1/USBip-0.9.8.1-x64.exe"
        );
        for (option, value) in [
            ("--proto", "=https"),
            ("--proto-redir", "=https"),
            ("--max-filesize", "26083632"),
        ] {
            assert!(args.windows(2).any(|p| p[0] == option && p[1] == value));
        }
    }

    #[test]
    #[ignore = "Lädt und prüft das Original-Setup von USBip. Keine Installation."]
    fn check_driver_release() -> Result<()> {
        let dir = tempfile::tempdir()?;
        #[cfg(windows)]
        let system = super::super::platform::system_dir()?;
        #[cfg(not(windows))]
        let system = {
            std::os::unix::fs::symlink("/usr/bin/curl", dir.path().join("curl.exe"))?;
            dir.path().to_owned()
        };
        DRIVER.fetch(dir.path(), &system)
    }

    #[test]
    fn controller_download_is_standalone_and_pinned() {
        let dir = Path::new("tmp");
        let command = VIIPER.command(dir, Path::new("system"));
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args[0], "-q");
        assert_eq!(args[args.len() - 2], dir.join("viiper.exe"));
        assert_eq!(args[args.len() - 1], VIIPER.url);
        assert_eq!(
            args.iter()
                .filter(|arg| arg.to_string_lossy().contains("://"))
                .count(),
            1
        );
        assert!(
            args.windows(2)
                .any(|p| p[0] == "--proto-redir" && p[1] == "=https")
        );
    }

    #[test]
    fn rejects_changed_short_and_oversized_downloads() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("test");
        let sample = Download {
            name: "test",
            url: "",
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        std::fs::write(&path, "abc")?;
        sample.verify(&path)?;
        for data in ["", "abd", "abcd"] {
            std::fs::write(&path, data)?;
            assert!(sample.verify(&path).is_err());
        }
        Ok(())
    }

    #[test]
    #[ignore = "Lädt die beiden echten Release-Dateien. Startet keine Windows-Software."]
    fn check_releases() -> Result<()> {
        let dir = tempfile::tempdir()?;
        #[cfg(windows)]
        let system = super::super::platform::system_dir()?;
        #[cfg(not(windows))]
        let system = {
            for name in ["curl", "tar"] {
                std::os::unix::fs::symlink(
                    format!("/usr/bin/{name}"),
                    dir.path().join(format!("{name}.exe")),
                )?;
            }
            dir.path().to_owned()
        };
        let tools = Tools::prepare(dir.path(), &system)?;
        assert!(tools.viiper.is_file() && tools.game.is_file());
        Ok(())
    }
}
