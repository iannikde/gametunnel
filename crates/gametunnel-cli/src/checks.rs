//! Prüfungen für die Prüfpunkte 2 (Loopback-Bereich) und 4/5 (Relays).

use std::path::Path;

use anyhow::Result;
use gametunnel_core::net::check_loopback_range;
use gametunnel_core::relays::{RelaySettings, measure_latencies};

/// Prüfpunkt 2: Antwortet das System auf 127.0.0.2 bis 127.0.0.`last`?
pub async fn loopback(last: u8) {
    println!("Prüfe 127.0.0.2 bis 127.0.0.{last} (TCP und UDP) …");
    let results = check_loopback_range(last).await;
    let mut all_ok = true;
    for r in &results {
        let tcp = r
            .tcp
            .as_ref()
            .map_or_else(|e| format!("Fehler: {e}"), |_| "ok".to_owned());
        let udp = r
            .udp
            .as_ref()
            .map_or_else(|e| format!("Fehler: {e}"), |_| "ok".to_owned());
        all_ok &= r.tcp.is_ok() && r.udp.is_ok();
        println!("  {:<12} TCP {tcp:<10} UDP {udp}", r.ip);
    }
    if all_ok {
        println!("Ergebnis: Der ganze Bereich funktioniert ohne Einrichtung.");
    } else {
        println!("Ergebnis: Nicht alle Adressen funktionieren. Bitte die Ausgabe weitergeben.");
    }
}

/// Prüfpunkt 4/5: Antwortzeit jedes Relays aus `relays.toml`.
pub async fn relays(dir: &Path) -> Result<()> {
    let path = dir.join("relays.toml");
    let settings = RelaySettings::load_or_create(&path)?;
    println!("Relays aus {}:", path.display());
    for r in measure_latencies(&settings).await? {
        let rtt = match &r.rtt {
            Ok(d) => format!("{} ms", d.as_millis()),
            Err(e) => format!("nicht erreichbar ({e})"),
        };
        println!(
            "  {:<46} {:<11} {rtt}",
            r.url.to_string(),
            r.region.unwrap_or("?")
        );
    }
    if let Some(region) = &settings.prefer_region {
        println!("Bevorzugte Region: {region}");
    }
    Ok(())
}
