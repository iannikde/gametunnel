//! Einmalige, ausdrücklich gewählte Einrichtung auf dem Host.
use anyhow::{Result, bail, ensure};

#[cfg(windows)]
mod setup;
#[cfg(windows)]
pub use setup::{driver_status, install_driver};

// Inno Setup darf weder andere Programme schließen noch den PC neu starten.
const PARAMETERS: &str =
    "/SILENT /NORESTART /RESTARTEXITCODE=3010 /SP- /NOCLOSEAPPLICATIONS /NORESTARTAPPLICATIONS";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverStatus {
    Missing,
    Ready,
    Restart,
}

fn install<T>(
    mut status: impl FnMut() -> Result<DriverStatus>,
    fetch: impl FnOnce() -> Result<T>,
    run: impl FnOnce(&T) -> Result<u32>,
) -> Result<DriverStatus> {
    use DriverStatus::*;
    let current = status()?;
    if current != Missing {
        return Ok(current);
    }
    let installer = fetch()?;
    // Falls der Treiber während des Downloads anderweitig installiert wurde,
    // darf das USBip-Setup ihn nicht automatisch ersetzen.
    let current = status()?;
    if current != Missing {
        return Ok(current);
    }
    match run(&installer)? {
        0 | 3010 => {
            ensure!(
                status()? != Missing,
                "Windows meldet nach der Einrichtung keinen USBip-Treiber. Prüfe die Installation."
            );
            // USBip 0.9.8.1 fordert auch bei bereits sichtbarem Gerät einen Neustart.
            Ok(Restart)
        }
        2 | 5 => bail!("Die Treiberinstallation wurde abgebrochen."),
        8 => bail!("Starte Windows neu und versuche die Treiberinstallation noch einmal."),
        code => bail!("Die Treiberinstallation ist fehlgeschlagen (USBip-Code {code})."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DriverStatus::*;

    #[test]
    fn existing_or_inactive_driver_is_never_replaced() -> Result<()> {
        for state in [Ready, Restart] {
            assert_eq!(
                install(|| Ok(state), || panic!("Download"), |_: &()| panic!("UAC"))?,
                state
            );
            let mut steps = [Missing, state].into_iter();
            assert_eq!(
                install(|| Ok(steps.next().unwrap()), || Ok(()), |_| panic!("UAC"))?,
                state
            );
        }
        Ok(())
    }

    #[test]
    fn blocked_checks_and_broken_downloads_never_reach_uac() {
        assert!(
            install(
                || anyhow::bail!("Registry"),
                || panic!("Download"),
                |_: &()| panic!("UAC")
            )
            .is_err()
        );
        assert!(
            install(
                || Ok(Missing),
                || anyhow::bail!("Prüfsumme"),
                |_: &()| panic!("UAC")
            )
            .is_err()
        );
    }

    #[test]
    fn installation_requires_registration_and_restart() -> Result<()> {
        for code in [0, 3010] {
            for result in [Ready, Restart] {
                let mut steps = [Missing, Missing, result].into_iter();
                assert_eq!(
                    install(
                        || Ok(steps.next().unwrap()),
                        || Ok(42),
                        |file| {
                            assert_eq!(*file, 42);
                            Ok(code)
                        }
                    )?,
                    Restart
                );
            }
            assert!(install(|| Ok(Missing), || Ok(()), |_| Ok(code)).is_err());
        }
        Ok(())
    }

    #[test]
    fn cancellation_failure_and_pending_reboot_are_distinct() {
        for (code, message) in [
            (2, "abgebrochen"),
            (5, "abgebrochen"),
            (8, "neu"),
            (3, "fehlgeschlagen"),
        ] {
            let error = install(|| Ok(Missing), || Ok(()), |_| Ok(code)).unwrap_err();
            assert!(error.to_string().contains(message));
        }
        let flags: Vec<_> = PARAMETERS.split_ascii_whitespace().collect();
        for required in [
            "/SILENT",
            "/NORESTART",
            "/RESTARTEXITCODE=3010",
            "/NOCLOSEAPPLICATIONS",
        ] {
            assert!(flags.contains(&required));
        }
    }
}
