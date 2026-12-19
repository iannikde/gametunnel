//! `gametunnel join <ID>`: einem Host beitreten.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use gametunnel_core::ALPN;
use gametunnel_core::forward::friend::FriendTunnel;
use gametunnel_core::net::choose_loopback;
use gametunnel_core::paths::{current_path, direct_connection_rate, watch_path_switches};
use gametunnel_core::profile::{GameProfile, Protocol};
use iroh::{Endpoint, EndpointId};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::watch;

use crate::{home_relay, open_endpoint, ports_text};

const RETRY: Duration = Duration::from_secs(5);
const STATUS_EVERY: Duration = Duration::from_secs(30);

pub async fn run(
    dir: &Path,
    host_id: EndpointId,
    profile: GameProfile,
    ip: Ipv4Addr,
    relay_only: bool,
) -> Result<()> {
    let (ip, fell_back) = choose_loopback(ip);
    if fell_back {
        println!("Hinweis: Dieses System kennt nur 127.0.0.1, nutze diese Adresse.");
        println!("         (macOS: sudo ifconfig lo0 alias 127.0.0.2 up)");
    }

    let (conn_tx, conn_rx) = watch::channel(None);
    let tunnel = FriendTunnel::new(conn_rx);
    let mut listeners = tokio::task::JoinSet::new();
    let mut conflicts = Vec::new();
    for spec in profile.ports.iter().copied() {
        let bind = (ip, spec.port);
        match spec.protocol {
            Protocol::Tcp => match TcpListener::bind(bind).await {
                Ok(l) => {
                    let (t, port) = (tunnel.clone(), spec.port);
                    listeners.spawn(async move { t.serve_tcp(l, port).await });
                }
                Err(e) => conflicts.push(format!("{spec}: {e}")),
            },
            Protocol::Udp => match UdpSocket::bind(bind).await {
                Ok(s) => {
                    let t = tunnel.clone();
                    let (s, port) = (Arc::new(s), spec.port);
                    listeners.spawn(async move { t.serve_udp(s, port).await });
                }
                Err(e) => conflicts.push(format!("{spec}: {e}")),
            },
        }
    }
    if !conflicts.is_empty() {
        bail!(
            "Port belegt (läuft das Spiel oder ein Server schon hier?):\n  {}",
            conflicts.join("\n  ")
        );
    }
    {
        let t = tunnel.clone();
        listeners.spawn(async move { t.sweep_idle().await });
    }

    let endpoint = open_endpoint(dir, false, relay_only).await?;
    let relay = home_relay(&endpoint).await;
    let address = match profile.main_port() {
        Some(port) => format!("{ip}:{port}"),
        None => ip.to_string(),
    };
    println!("GameTunnel – Mitspielen");
    println!("  Host:    {host_id}");
    println!("  Spiel:   {} ({})", profile.name, ports_text(&profile));
    println!("  Relay:   {relay}");
    println!();
    println!("Adresse im Spiel: {address}");
    println!("  {}", profile.hint);
    println!("Beenden mit Strg+C.");

    tokio::select! {
        _ = connect_loop(&endpoint, host_id, &tunnel, &conn_tx) => {}
        _ = tokio::signal::ctrl_c() => println!("\nBeende …"),
    }
    match direct_connection_rate(&endpoint) {
        Some(rate) => println!("direct_connection_rate: {:.0} %", rate * 100.0),
        None => println!("direct_connection_rate: keine Verbindung zustande gekommen"),
    }
    endpoint.close().await;
    Ok(())
}

async fn connect_loop(
    endpoint: &Endpoint,
    host_id: EndpointId,
    tunnel: &FriendTunnel,
    conn_tx: &watch::Sender<Option<iroh::endpoint::Connection>>,
) {
    loop {
        println!("Verbinde mit Host …");
        let conn = match endpoint.connect(host_id, ALPN).await {
            Ok(conn) => conn,
            Err(e) => {
                println!(
                    "Host nicht erreichbar: {e}. Neuer Versuch in {} s.",
                    RETRY.as_secs()
                );
                tokio::time::sleep(RETRY).await;
                continue;
            }
        };
        let path = current_path(&conn)
            .map(|p| p.to_string())
            .unwrap_or_default();
        println!("Verbunden ({path}).");
        conn_tx.send_replace(Some(conn.clone()));

        let watcher = tokio::spawn(watch_path_switches(conn.clone(), |s| {
            println!(
                "Wegwechsel nach {:.1} s → {} ({})",
                s.after.as_secs_f64(),
                s.to,
                s.remote
            );
        }));
        let status = {
            let conn = conn.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(STATUS_EVERY).await;
                    if let Some(p) = current_path(&conn) {
                        let stats = conn.stats();
                        println!(
                            "Status: {p}, gesendet {} Pakete, verloren {}",
                            stats.sent_packets, stats.lost_packets
                        );
                    }
                }
            })
        };
        let reason = tunnel.pump(&conn).await;
        watcher.abort();
        status.abort();
        conn_tx.send_replace(None);
        println!(
            "Verbindung getrennt: {reason}. Neuer Versuch in {} s.",
            RETRY.as_secs()
        );
        tokio::time::sleep(RETRY).await;
    }
}
