//! `gametunnel host`: Spielserver anbieten.

use anyhow::{Result, bail};
use gametunnel_core::app::GameTunnel;
use gametunnel_core::control::ServerStatus;
use gametunnel_core::host::HostStatus;

use crate::{HostArgs, ProfileArg, home_relay, password::Password, terminal::safe_text};

pub async fn run(app: &GameTunnel, args: &HostArgs, password: Option<Password>) -> Result<()> {
    let host = &app.host;
    if let Some(name) = &args.name {
        host.set_name(name)?;
    }
    if let Some(password) = password {
        host.set_password(&password)?;
    }
    if args.target_ip.is_some() {
        host.set_target_ip(args.target_ip)?;
    }
    for profile in &args.profile {
        let exists = host
            .snapshot()
            .servers
            .iter()
            .any(|s| s.profile_id == profile.id());
        if exists && *profile != ProfileArg::Custom {
            continue;
        }
        let ports = args.ports.as_ref().map(|p| p.0.clone()).unwrap_or_default();
        host.add_server(None, profile.id(), ports)?;
    }
    let status = host.snapshot();
    if status.servers.is_empty() {
        bail!("Kein Server angegeben, z. B. --profile satisfactory");
    }
    if !status.has_password {
        bail!("Noch kein Passwort festgelegt, bitte --password angeben");
    }
    host.set_enabled(true)?;

    let relay = home_relay(&app.endpoint).await;
    let status = host.snapshot();
    println!("GameTunnel – Host „{}“", safe_text(&status.name));
    println!("  Host-ID: {}", status.host_id);
    println!("  Relay:   {relay}");
    println!();
    println!(
        "Freund startet: gametunnel join {} --password",
        status.host_id
    );
    println!("Beenden mit Strg+C.");
    println!();

    let mut rx = host.status();
    let mut last = Summary::default();
    loop {
        let summary = Summary::of(&rx.borrow_and_update());
        summary.print_changes(&last);
        last = summary;
        tokio::select! {
            changed = rx.changed() => if changed.is_err() { break },
            _ = tokio::signal::ctrl_c() => { println!("\nBeende …"); break; }
        }
    }
    host.set_enabled(false)?;
    Ok(())
}

/// Was sich für die Ausgabe lohnt: Server-Status und Freunde.
#[derive(Default, PartialEq)]
struct Summary {
    target: Option<String>,
    servers: Vec<(String, ServerStatus)>,
    friends: Vec<(String, bool, Option<String>)>,
}

impl Summary {
    fn of(status: &HostStatus) -> Self {
        Self {
            target: status.target_ip.clone(),
            servers: status
                .servers
                .iter()
                .map(|s| (safe_text(&s.name), s.status))
                .collect(),
            friends: status
                .friends
                .iter()
                .map(|f| {
                    (
                        safe_text(&f.name),
                        f.online,
                        f.path.as_ref().map(|p| p.kind.to_string()),
                    )
                })
                .collect(),
        }
    }

    fn print_changes(&self, before: &Self) {
        if self.target != before.target {
            match &self.target {
                Some(ip) => println!("Spielserver auf {ip}"),
                None => println!("Hosten pausiert, keine LAN-Adresse gefunden."),
            }
        }
        for server in &self.servers {
            if !before.servers.contains(server) {
                let state = match server.1 {
                    ServerStatus::Online => "läuft",
                    ServerStatus::Offline => "aus",
                    ServerStatus::Unknown => "Status unbekannt (nur UDP)",
                };
                println!("Server {}: {state}", server.0);
            }
        }
        for friend in &self.friends {
            if !before.friends.contains(friend) {
                match (&friend.1, &friend.2) {
                    (true, Some(path)) => println!("Freund {} online ({path})", friend.0),
                    (true, None) => println!("Freund {} online", friend.0),
                    (false, _) => println!("Freund {} offline", friend.0),
                }
            }
        }
    }
}
