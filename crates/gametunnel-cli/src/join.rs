//! `gametunnel join <ID>`: einem Host beitreten.

use anyhow::Result;
use gametunnel_core::app::GameTunnel;
use gametunnel_core::friend::{HostView, SessionState};
use gametunnel_core::paths::direct_connection_rate;
use iroh::EndpointId;

use crate::{home_relay, password::Password, terminal::safe_text};

pub async fn run(app: &GameTunnel, host_id: EndpointId, password: Option<Password>) -> Result<()> {
    app.friend
        .add_host(host_id, password.as_deref().map(String::as_str))?;
    drop(password);
    let relay = home_relay(&app.endpoint).await;
    println!("GameTunnel – Mitspielen");
    println!("  Host:  {host_id}");
    println!("  Relay: {relay}");
    println!("Beenden mit Strg+C.");
    println!();

    let mut rx = app.friend.status();
    let mut last: Option<HostView> = None;
    loop {
        let view = rx
            .borrow_and_update()
            .hosts
            .iter()
            .find(|h| h.id == host_id.to_string())
            .cloned();
        if let Some(view) = &view {
            print_changes(view, last.as_ref());
        }
        last = view;
        tokio::select! {
            changed = rx.changed() => if changed.is_err() { break },
            _ = tokio::signal::ctrl_c() => { println!("\nBeende …"); break; }
        }
    }
    match direct_connection_rate(&app.endpoint) {
        Some(rate) => println!("direct_connection_rate: {:.0} %", rate * 100.0),
        None => println!("direct_connection_rate: keine Verbindung zustande gekommen"),
    }
    Ok(())
}

fn print_changes(view: &HostView, before: Option<&HostView>) {
    if before.is_none_or(|b| b.state != view.state) {
        match &view.state {
            SessionState::Connecting => println!("Verbinde mit Host …"),
            SessionState::Online => println!("Verbunden mit „{}“.", safe_text(&view.name)),
            SessionState::Present => println!(
                "„{}“ ist online, hostet aber gerade nicht.",
                safe_text(&view.name)
            ),
            SessionState::Offline { reason } => {
                println!("Offline: {}. Neuer Versuch folgt.", safe_text(reason))
            }
            SessionState::NeedsPassword { reason } => {
                println!("{}. Neu starten mit --password.", safe_text(reason));
            }
            SessionState::Blocked { reason } => println!("Abgewiesen: {}.", safe_text(reason)),
        }
        if view.loopback_fallback && view.state == SessionState::Online {
            println!(
                "Hinweis: Dieses System kennt nur 127.0.0.1 (macOS: sudo ifconfig lo0 alias 127.0.0.2 up)."
            );
        }
    }
    let path_kind = |v: &HostView| v.path.as_ref().map(|p| p.kind);
    if before.is_none_or(|b| path_kind(b) != path_kind(view))
        && let Some(path) = &view.path
    {
        println!("Weg: {}", safe_text(&path.to_string()));
    }
    if before.is_none_or(|b| b.servers != view.servers) && !view.servers.is_empty() {
        println!("Server von „{}“:", safe_text(&view.name));
        for s in &view.servers {
            let state = match s.status {
                gametunnel_core::control::ServerStatus::Online => "● läuft",
                gametunnel_core::control::ServerStatus::Offline => "○ aus",
                gametunnel_core::control::ServerStatus::Unknown => "◌ unbekannt",
            };
            println!(
                "  {:<20} {:<22} {state}",
                safe_text(&s.name),
                safe_text(&s.address)
            );
            println!("    {}", safe_text(&s.hint));
            for c in &s.conflicts {
                println!("    Achtung: {}", safe_text(c));
            }
        }
    }
}
