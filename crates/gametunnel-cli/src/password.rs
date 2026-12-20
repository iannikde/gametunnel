//! Passwörter werden erst nach dem Parsen abgefragt und nicht in den Argumenten gehalten.

use std::io::{self, BufRead, IsTerminal};

use anyhow::{Context, Result, ensure};
use zeroize::Zeroizing;

pub(crate) type Password = Zeroizing<String>;
const MAX_BYTES: usize = 4096;

#[derive(Debug, clap::Args)]
pub(crate) struct PasswordInput {
    /// Passwort nach dem Start verdeckt eingeben.
    #[arg(long, conflicts_with = "password_stdin")]
    password: bool,
    /// Passwort aus der ersten Zeile einer Pipe lesen (UTF-8, max. 4096 Bytes).
    #[arg(long)]
    password_stdin: bool,
}

impl PasswordInput {
    pub(crate) fn read(&self) -> Result<Option<Password>> {
        let password = if self.password {
            Password::new(rpassword::prompt_password("Passwort (verdeckt): ").context(
                "Verdeckte Eingabe nicht möglich, für eine Pipe --password-stdin verwenden",
            )?)
        } else if self.password_stdin {
            let stdin = io::stdin();
            ensure!(
                !stdin.is_terminal(),
                "Für die verdeckte Eingabe --password verwenden"
            );
            read_line(stdin.lock())?
        } else {
            return Ok(None);
        };
        ensure!(!password.trim().is_empty(), "Passwort darf nicht leer sein");
        Ok(Some(password))
    }
}

fn read_line(input: impl BufRead) -> Result<Password> {
    // Zwei weitere Bytes für das Windows-Zeilenende, nie ein gekürztes Passwort übernehmen.
    let mut password = Password::new(String::with_capacity(MAX_BYTES + 2));
    input
        .take((MAX_BYTES + 2) as u64)
        .read_line(&mut password)
        .context("Passwort aus der Pipe konnte nicht gelesen werden")?;
    if password.ends_with('\n') {
        password.pop();
        if password.ends_with('\r') {
            password.pop();
        }
    }
    ensure!(
        password.len() <= MAX_BYTES,
        "Passwort aus der Pipe ist zu lang"
    );
    Ok(password)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_first_line_and_accepts_windows_line_endings() {
        let password = read_line("ä ö\r\nzweite Zeile".as_bytes()).unwrap();
        assert_eq!(*password, "ä ö");
        assert_eq!(
            *read_line("ohne Umbruch".as_bytes()).unwrap(),
            "ohne Umbruch"
        );
    }

    #[test]
    fn does_not_silently_truncate_long_passwords() {
        let max = "x".repeat(MAX_BYTES);
        assert_eq!(*read_line(format!("{max}\r\n").as_bytes()).unwrap(), max);
        assert!(read_line(format!("{max}x\n").as_bytes()).is_err());
        assert!(read_line(format!("{max}\r\r\n").as_bytes()).is_err());
    }
}
