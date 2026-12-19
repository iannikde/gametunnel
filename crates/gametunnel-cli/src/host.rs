//! `gametunnel host`: Spielserver anbieten.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::path::Path;

use anyhow::{Context, Result};
use gametunnel_core::forward::host::HostForwarder;
use gametunnel_core::net::lan_ip;
use gametunnel_core::paths::{current_path, watch_path_switches};
use gametunnel_core::profile::GameProfile;
use tokio::sync::watch;

use crate::{home_relay, open_endpoint, ports_text};

pub async fn run(dir: &Path, profile: GameProfile, target_ip: Option<IpAddr>) -> Result<()> {
    let target_ip = match target_ip {
        Some(ip) => ip,
        None => lan_ip().context("LAN-Adresse nicht gefunden, bitte --target-ip angeben")?,
    };
    let endpoint = open_endpoint(dir, true, false).await?;
    let relay = home_relay(&endpoint).await;

    println!("GameTunnel – Host");
    println!("  Host-ID: {}", endpoint.id());
    println!("  Spiel:   {} ({})", profile.name, ports_text(&profile));
    println!("  Ziel:    Spielserver auf {target_ip}");
    println!("  Relay:   {relay}");
    println!();
    println!(
        "Freund startet: gametunnel join {} --profile {}",
        endpoint.id(),
        profile.id
    );
    println!("Beenden mit Strg+C.");

    let allowed: BTreeSet<_> = profile.ports.iter().copied().collect();
    let (_allowed_tx, allowed_rx) = watch::channel(allowed);
    let forwarder = HostForwarder::new(target_ip, allowed_rx);

    let accept_loop = async {
        while let Some(incoming) = endpoint.accept().await {
            let forwarder = forwarder.clone();
            tokio::spawn(async move {
                let conn = match incoming.await {
                    Ok(conn) => conn,
                    Err(e) => {
                        println!("Verbindungsversuch gescheitert: {e}");
                        return;
                    }
                };
                let who = conn.remote_id().fmt_short().to_string();
                let path = current_path(&conn)
                    .map(|p| p.to_string())
                    .unwrap_or_default();
                println!("[{who}] verbunden ({path})");
                let watcher = {
                    let who = who.clone();
                    tokio::spawn(watch_path_switches(conn.clone(), move |s| {
                        println!(
                            "[{who}] Wegwechsel nach {:.1} s → {} ({})",
                            s.after.as_secs_f64(),
                            s.to,
                            s.remote
                        );
                    }))
                };
                let reason = forwarder.serve(conn).await;
                watcher.abort();
                println!("[{who}] getrennt: {reason}");
            });
        }
    };

    tokio::select! {
        _ = accept_loop => {}
        _ = tokio::signal::ctrl_c() => println!("\nBeende …"),
    }
    endpoint.close().await;
    Ok(())
}
