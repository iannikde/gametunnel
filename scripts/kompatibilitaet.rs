//! Prüft zwei echte Versionen über lokale iroh-Verbindungen. Aufruf über kompatibilitaet.sh.

// Der Pfad gilt im temporären examples-Ordner des jeweiligen Kerns.
#[rustfmt::skip]
#[path = "../tests/common/mod.rs"]
mod common;

use std::env;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use common::{LOCALHOST, pattern, tcp_roundtrip, udp_roundtrip};
use gametunnel_core::ALPN;
use gametunnel_core::config::ConfigDir;
use gametunnel_core::endpoint::{load_or_create_secret_key, transport_config};
use gametunnel_core::friend::{FriendService, SessionState};
use gametunnel_core::host::HostService;
use gametunnel_core::invite::{invite_link, invite_text, parse_host_id};
use gametunnel_core::net::lan_ip;
use gametunnel_core::profile::{CUSTOM_PROFILE_ID, PortSpec};
use iroh::address_lookup::MemoryLookup;
use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr};
use tokio::net::{TcpListener, UdpSocket};
use tokio::process::Command;
use tokio::time::timeout;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PASSWORD: &str = "Testspiel nur auf diesem Rechner";
/// Kennen die Anwesenheit ohne Hosten noch nicht. Die Liste bleibt, wie sie ist.
const WITHOUT_PRESENCE: [&str; 8] = [
    "0.1.0",
    "0.2.0",
    "0.3.0",
    "0.3.1-experimental.1",
    "0.3.1-experimental.2",
    "0.3.1-experimental.3",
    "0.3.1-experimental.4",
    "0.3.1-experimental.5",
];

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [guest, version] => {
            assert_eq!(version, env!("CARGO_PKG_VERSION"));
            host(guest).await
        }
        [login, host_port, port, transport, link, text, version] => {
            timeout(
                Duration::from_secs(30),
                friend(
                    login,
                    host_port.parse()?,
                    port.parse()?,
                    transport.parse()?,
                    link,
                    text,
                    version,
                ),
            )
            .await?
        }
        _ => Err("Bitte über scripts/kompatibilitaet.sh starten".into()),
    }
}

async fn host(guest: &str) -> Result<()> {
    // Keine öffentlichen Relays oder Verzeichnisse. Nur die beiden Testprozesse.
    let ep = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))?
        .alpns(vec![ALPN.to_vec()])
        .transport_config(transport_config())
        .bind()
        .await?;
    let host_port = ep
        .bound_sockets()
        .into_iter()
        .next()
        .ok_or("Kein Socket")?
        .port();
    let service = HostService::start(ep.clone(), ConfigDir::new("host"))?;
    let (ip, ports) = game().await?;
    let port = ports[0].port;
    let transport = ports.contains(&PortSpec::tcp(port));
    service.set_target_ip(Some(ip))?;
    service.set_name("Testgruppe")?;
    service.set_password(PASSWORD)?;
    service.add_server(Some("Spielabend"), CUSTOM_PROFILE_ID, ports)?;
    service.set_enabled(true)?;

    // Vier getrennte Starts mit demselben Freundesprofil. Der spätere
    // Wiedereintritt muss selbst nach Passwortwechsel über die Allowlist gehen.
    for login in ["first", "known", "paused", "removed"] {
        service.set_enabled(login != "paused")?;
        let mut command = Command::new(guest);
        command
            .kill_on_drop(true)
            .arg(login)
            .arg(host_port.to_string())
            .arg(port.to_string())
            .arg(transport.to_string())
            .arg(invite_link(&ep.id()))
            .arg(invite_text("Testgruppe", &ep.id()))
            .arg(env!("CARGO_PKG_VERSION"));
        let status = timeout(Duration::from_secs(45), command.status()).await??;
        if !status.success() {
            return Err(format!("Gegenstelle fehlgeschlagen ({login}): {status}").into());
        }
        let allowed = service.snapshot().friends;
        if login == "removed" {
            assert!(allowed.is_empty());
        } else {
            assert_eq!(allowed.len(), 1);
            match login {
                "first" => service.set_password("Geändertes Testpasswort")?,
                "paused" => service.remove_friend(&allowed[0].id.parse()?)?,
                _ => {}
            }
        }
    }
    service.shutdown();
    ep.close().await;
    Ok(())
}

async fn friend(
    login: &str,
    host_port: u16,
    port: u16,
    transport: bool,
    link: &str,
    text: &str,
    host_version: &str,
) -> Result<()> {
    let id = parse_host_id(link).ok_or("Einladungslink nicht lesbar")?;
    assert_eq!(parse_host_id(text), Some(id));
    let lookup = MemoryLookup::new();
    let addr = TransportAddr::Ip(SocketAddr::new(LOCALHOST, host_port));
    lookup.add_endpoint_info(EndpointAddr::from_parts(id, [addr]));
    let dir = ConfigDir::new("friend");
    let ep = Endpoint::builder(presets::Minimal)
        .secret_key(load_or_create_secret_key(&dir.key())?)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))?
        .address_lookup(lookup)
        .transport_config(transport_config())
        .bind()
        .await?;
    let service = FriendService::start(ep.clone(), dir)?;
    if login == "first" {
        service.add_host(id, Some(PASSWORD))?;
    }
    let mut status = service.status();
    let state = status
        .wait_for(|s| s.hosts.iter().any(|h| h.state != SessionState::Connecting))
        .await?
        .clone();
    let [host] = &state.hosts[..] else {
        return Err("Genau ein Host erwartet".into());
    };
    assert_eq!(host.id, id.to_string());
    if login == "removed" {
        assert!(matches!(host.state, SessionState::NeedsPassword { .. }));
    } else if login == "paused" {
        // Der Zustand „Present“ fehlt in alten Kernen, deshalb der Vergleich als Text.
        let presence = [host_version, env!("CARGO_PKG_VERSION")]
            .iter()
            .all(|version| !WITHOUT_PRESENCE.contains(version));
        let seen = format!("{:?}", host.state);
        if presence {
            assert_eq!(seen, "Present");
        } else {
            assert!(seen.contains("keine Server"), "{seen}");
        }
        assert!(host.servers.is_empty());
    } else {
        assert_eq!(host.state, SessionState::Online);
        assert_eq!(host.name, "Testgruppe");
        let [server] = &host.servers[..] else {
            return Err("Genau ein Server erwartet".into());
        };
        assert_eq!(server.name, "Spielabend");
        assert_eq!(server.profile_id, CUSTOM_PROFILE_ID);
        assert!(server.conflicts.is_empty(), "{:?}", server.conflicts);
        let address: SocketAddr = server.address.parse()?;
        assert!(address.ip().is_loopback());
        assert_eq!(address.port(), port);
        if transport {
            assert_eq!(server.ports, [PortSpec::tcp(port), PortSpec::udp(port)]);
            let data = pattern(64_000, 17);
            assert!(tcp_roundtrip(address, &data).await? == data, "TCP");
            let player = UdpSocket::bind((address.ip(), 0)).await?;
            for size in [48, 4096] {
                let data = pattern(size, 29);
                assert!(
                    udp_roundtrip(&player, address, &data).await? == data,
                    "UDP {size}"
                );
            }
            println!("TCP, kleine und große UDP-Pakete OK");
        } else {
            assert_eq!(server.ports, [PortSpec::udp(port)]);
        }
    }
    service.shutdown();
    ep.close().await;
    println!("Freund {}: {login} OK", env!("CARGO_PKG_VERSION"));
    Ok(())
}

/// Spielserver auf der eigenen privaten Adresse, Antworten nur an diesen Rechner.
async fn game() -> Result<(IpAddr, Vec<PortSpec>)> {
    let ip = match lan_ip() {
        Ok(IpAddr::V4(ip)) if ip.is_private() => IpAddr::V4(ip),
        _ if env::var_os("CI").is_some() => {
            return Err("Für TCP/UDP braucht CI eine private IPv4-Adresse".into());
        }
        _ => {
            eprintln!(
                "Keine private IPv4-Adresse. Prüfe nur Anmeldung und Serverliste, überspringe TCP/UDP."
            );
            let port = UdpSocket::bind((LOCALHOST, 0)).await?.local_addr()?.port();
            return Ok(("192.0.2.1".parse()?, vec![PortSpec::udp(port)]));
        }
    };
    let tcp = TcpListener::bind((ip, 0)).await?;
    let port = tcp.local_addr()?.port();
    let udp = UdpSocket::bind((ip, port)).await?;
    tokio::spawn(async move {
        while let Ok((mut stream, source)) = tcp.accept().await {
            if source.ip() == ip {
                let (mut reader, mut writer) = stream.split();
                let _ = tokio::io::copy(&mut reader, &mut writer).await;
            }
        }
    });
    tokio::spawn(async move {
        let mut data = [0; 4096];
        while let Ok((n, source)) = udp.recv_from(&mut data).await {
            if source.ip() == ip {
                let _ = udp.send_to(&data[..n], source).await;
            }
        }
    });
    Ok((ip, vec![PortSpec::tcp(port), PortSpec::udp(port)]))
}
