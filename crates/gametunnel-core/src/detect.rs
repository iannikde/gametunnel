//! Laufende Spielserver erkennen, damit der Host sie mit einem Klick übernimmt.
//!
//! Nur ein Hinweis: Ein Profil gilt als erkannt, wenn alle seine Ports belegt
//! sind. TCP wird per Verbindung zur Zieladresse geprüft. UDP lässt sich nur
//! auf diesem PC prüfen: Ist der Port belegt, schlägt das eigene Binden fehl.

use std::collections::BTreeSet;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use tokio::task::JoinSet;

use crate::net::{lan_ip, tcp_port_open};
use crate::profile::{GameProfile, PortSpec, Protocol};

const TCP_TIMEOUT: Duration = Duration::from_millis(400);

/// IDs der Profile, deren Server gerade laufen. Ein Profil, dessen Ports ganz
/// in einem anderen erkannten Profil stecken (Terraria TCP 7777 in
/// Satisfactory), fällt weg.
pub async fn detect_servers(profiles: &[GameProfile], target: IpAddr) -> Vec<String> {
    let local = target.is_loopback() || lan_ip().is_ok_and(|ip| ip == target);
    let mut checks = JoinSet::new();
    for profile in profiles {
        let profile = profile.clone();
        checks.spawn(async move {
            let running = profile_running(&profile.ports, target, local).await;
            running.then_some(profile)
        });
    }
    let mut found = Vec::new();
    while let Some(result) = checks.join_next().await {
        if let Ok(Some(profile)) = result {
            found.push(profile);
        }
    }
    let sets: Vec<(String, BTreeSet<PortSpec>)> = found
        .iter()
        .map(|p| (p.id.clone(), p.ports.iter().copied().collect()))
        .collect();
    let mut ids: Vec<String> = sets
        .iter()
        .filter(|(id, ports)| {
            !sets
                .iter()
                .any(|(other, bigger)| other != id && ports.is_subset(bigger) && ports != bigger)
        })
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort();
    ids
}

async fn profile_running(ports: &[PortSpec], target: IpAddr, local: bool) -> bool {
    let mut checked = 0;
    for spec in ports {
        let busy = match spec.protocol {
            Protocol::Tcp => tcp_port_open(SocketAddr::new(target, spec.port), TCP_TIMEOUT).await,
            Protocol::Udp if local => udp_port_busy(spec.port),
            Protocol::Udp => continue,
        };
        if !busy {
            return false;
        }
        checked += 1;
    }
    checked > 0
}

fn udp_port_busy(port: u16) -> bool {
    match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)) {
        Ok(_) => false,
        Err(e) => e.kind() == io::ErrorKind::AddrInUse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn profile(id: &str, ports: Vec<PortSpec>) -> GameProfile {
        GameProfile {
            id: id.into(),
            name: id.into(),
            ports,
            hint: String::new(),
        }
    }

    #[tokio::test]
    async fn finds_running_server_and_drops_contained_profile() {
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tcp_port = tcp.local_addr().unwrap().port();
        let udp = UdpSocket::bind("0.0.0.0:0").unwrap();
        let udp_port = udp.local_addr().unwrap().port();
        let closed = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let profiles = vec![
            profile("klein", vec![PortSpec::tcp(tcp_port)]),
            profile(
                "gross",
                vec![PortSpec::udp(udp_port), PortSpec::tcp(tcp_port)],
            ),
            profile("aus", vec![PortSpec::tcp(closed)]),
        ];
        let found = detect_servers(&profiles, IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
        assert_eq!(found, vec!["gross".to_string()]);
    }

    #[tokio::test]
    async fn udp_only_profile_on_other_pc_is_not_guessed() {
        let udp = UdpSocket::bind("0.0.0.0:0").unwrap();
        let port = udp.local_addr().unwrap().port();
        let profiles = vec![profile("udp", vec![PortSpec::udp(port)])];
        // 192.0.2.1 ist eine Dokumentationsadresse, also nie dieser PC.
        let found = detect_servers(&profiles, "192.0.2.1".parse().unwrap()).await;
        assert!(found.is_empty());
    }
}
