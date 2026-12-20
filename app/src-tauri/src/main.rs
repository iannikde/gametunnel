//! Einstieg der Desktop-App. Alles Weitere steht in `lib.rs`.

// Unter Windows ohne Konsolenfenster starten (nur im Release-Build).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    gametunnel_app::run();
}
