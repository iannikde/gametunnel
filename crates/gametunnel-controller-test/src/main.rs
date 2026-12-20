//! Eigenständiger Hardwaretest ohne GameTunnel-Anmeldung oder Fernsteuerung.
#[cfg(any(windows, test))]
mod assets;
#[cfg(windows)]
mod controller;
#[cfg(any(windows, test))]
mod controls;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod trial;

#[cfg(not(windows))]
fn main() {
    eprintln!("Der Controller-Test benötigt Windows 11 (x64).");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    let result = trial::run();
    if let Err(error) = &result {
        eprintln!("\nTest gestoppt. {error:#}");
    }
    println!("\nZum Schließen die Eingabetaste drücken.");
    let _ = std::io::stdin().read_line(&mut String::new());
    if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
