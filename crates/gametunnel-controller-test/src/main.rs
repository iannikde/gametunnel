//! Eigenständiger Hardwaretest ohne GameTunnel-Anmeldung oder Fernsteuerung.
#[cfg(not(windows))]
fn main() {
    eprintln!("Der Controller-Test benötigt Windows 11 (x64).");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    let result = gametunnel_controller_test::run_local();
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
