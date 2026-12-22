use crate::{
    assets::Tools,
    controller::{Controller, Hub},
    controls::{Keys, Sample},
    platform,
};
use anyhow::{Context, Result, bail, ensure};
use std::io;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn confirm(question: &str) -> io::Result<bool> {
    println!("\n{question} [J/N] und Eingabetaste");
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "ja" | "j"
    ))
}

fn setup_driver() -> Result<()> {
    println!("Der Treiber usbip-win2 fehlt oder ist noch nicht aktiv.");
    println!("Falls gerade installiert, starte Windows neu und öffne den Test erneut.");
    println!("\nFür die Ersteinrichtung empfiehlt der Anbieter einen Wiederherstellungspunkt.");
    println!("Auf der Herstellerseite unter Assets die Datei USBip-0.9.8.1-x64.exe wählen.");
    println!("https://github.com/vadimgrn/usbip-win2/releases/tag/v.0.9.8.1");
    println!("Nur den offiziellen Treiber installieren. Er benötigt Administratorrechte.");
    println!("Danach den Test wieder per Doppelklick starten. Kein VIIPER-Setup nötig.");
    if confirm("Herstellerseite jetzt im Browser öffnen?")? {
        platform::driver_page()?;
    }
    Ok(())
}

pub fn run() -> Result<()> {
    println!("GameTunnel   |   Lokaler Controller-Test   |   Windows 11 (x64)\n");
    ensure!(
        !platform::elevated(),
        "Bitte normal per Doppelklick starten, ohne Administratorrechte."
    );
    if !platform::driver_present()? {
        return setup_driver();
    }
    println!("Treiber gefunden. Du brauchst nur eine Tastatur.");
    println!("Schließe andere Spiele und lasse vorhandene Controller angeschlossen.");
    println!("Der Test lädt VIIPER und C-Dogs SDL von GitHub (ca. 49 MB), prüft");
    println!("beide Downloads und startet sie aus einem temporären Ordner.");
    println!("Ein virtueller Xbox-Controller ist für Windows während des Tests sichtbar.");
    println!("Nur im aktiven Testspiel werden I, J, K, L, U und O als Gamepad benutzt.");
    println!("\nSo prüfst du beide Spieler");
    println!("  1. Im Intro X drücken. Mit Pfeiltasten und Enter 2 Spieler wählen.");
    println!("  2. Zum Beitreten einmal X, dann U drücken. Erst danach Done wählen.");
    println!("  3. Pfeil links und L gleichzeitig halten. Jede Figur bewegt sich separat.");
    println!("\nSpieler 1     |   Pfeiltasten und X");
    println!("Spieler 2     |   I J K L und U, zurück mit O");
    println!("Schließe das Spiel für die Auswertung.");
    if !confirm("Laden und lokalen Test starten?")? {
        return Ok(());
    }
    let dir = tempfile::Builder::new().prefix("GameTunnel-").tempdir()?;
    let tools = Tools::prepare(dir.path(), &platform::system_dir()?)?;
    println!("\n3/3  Prüfe, ob Windows eine Testbewegung und das Loslassen erkennt ...");
    let before = platform::slots();
    ensure!(
        before.contains(&None),
        "Alle vier Xbox-Plätze sind belegt. Trenne einen Controller und starte erneut."
    );
    let hub = Hub::connect(&tools.viiper, dir.path(), || true)?;
    let mut pad = hub.attach()?;
    let slot = pad.verify(before, || true)?;
    println!(
        "OK  Virtueller Xbox-Controller auf Platz {} reagiert.",
        slot + 1
    );
    println!("\nC-Dogs SDL startet. Wähle 2 Spieler und drücke erst X, dann U.\n");
    let result = play(&tools, &mut pad, slot);
    drop(pad);
    drop(hub);
    let deadline = Instant::now() + Duration::from_secs(3);
    while platform::slots()[slot].is_some() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(100));
    }
    if platform::slots()[slot].is_some() {
        println!("Windows meldet den Controllerplatz noch als belegt.");
    } else {
        println!("Controller getrennt.");
    }
    result
}

fn play(tools: &Tools, pad: &mut Controller<'_>, slot: usize) -> Result<()> {
    let mut command = Command::new(&tools.game);
    // Eigene Belegung und Netzwerkoptionen einer vorhandenen Installation ignorieren.
    command
        .current_dir(tools.game.parent().context("Spielordner fehlt")?)
        .env("XDG_CONFIG_HOME", ".")
        .env("CDOGS_CONFIG_DIR", ".")
        .arg(Tools::MISSION)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let (mut game, _job) =
        platform::launch(&mut command).context("C-Dogs SDL konnte nicht starten")?;
    let mut keys = Keys::default();
    let mut observed = 0;
    let mut focused_once = false;
    let mut last_seen = Instant::now();
    loop {
        if let Some(status) = game.0.try_wait()? {
            ensure!(
                status.success(),
                "C-Dogs SDL hat sich mit einem Fehler beendet ({status})."
            );
            break;
        }
        let focused = platform::focused(game.0.id());
        focused_once |= focused;
        let buttons = keys.poll(focused, platform::pressed);
        pad.send(Sample {
            buttons,
            ..Sample::default()
        })?;
        if let Some(actual) = platform::slots()[slot] {
            last_seen = Instant::now();
            if focused {
                observed |= actual.buttons;
            }
        } else if last_seen.elapsed() > Duration::from_secs(2) {
            bail!("Windows erkennt den Controller nicht mehr. Das Testspiel wird beendet.");
        }
        thread::sleep(Duration::from_millis(12));
    }
    ensure!(
        focused_once,
        "Das Spiel wurde nicht als aktives Fenster erkannt."
    );
    println!("\nWindows hat folgende Eingaben für Spieler 2 bestätigt");
    for (name, mask) in [("Beitritt (U)", 0x1000), ("Richtung (I/J/K/L)", 0x000f)] {
        println!(
            "  {name}   {}",
            if observed & mask != 0 {
                "OK"
            } else {
                "nicht erkannt"
            }
        );
    }
    println!("Entscheidend ist, ob beide Figuren im Spiel getrennt reagiert haben.");
    Ok(())
}
