//! Direkter Beitritt auf Windows. Pfad und Argumente kommen aus der App.

use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{Command, Stdio};

use gametunnel_core::control::ServerStatus;
use gametunnel_core::friend::{FriendStatus, SessionState};
use gametunnel_core::profile::PortSpec;

use crate::commands::CommandError;

const GAME_PORT: u16 = 34197;

#[cfg(windows)]
fn executable() -> Option<&'static Path> {
    use std::os::windows::fs::MetadataExt;

    const INSTALLATIONS: [&str; 3] = [
        r"C:\Program Files\Factorio\bin\x64\factorio.exe",
        r"C:\Program Files (x86)\Steam\steamapps\common\Factorio\bin\x64\factorio.exe",
        r"C:\Program Files\Steam\steamapps\common\Factorio\bin\x64\factorio.exe",
    ];
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    INSTALLATIONS.into_iter().map(Path::new).find(|path| {
        // Von der Wurzel aus prüfen, damit wir auch keinen umgeleiteten Ordner betreten.
        let parts: Vec<_> = path.ancestors().collect();
        parts.iter().rev().all(|part| {
            std::fs::symlink_metadata(part).is_ok_and(|metadata| {
                metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
                    && if part == path {
                        metadata.is_file()
                    } else {
                        metadata.is_dir()
                    }
            })
        })
    })
}

#[cfg(not(windows))]
fn executable() -> Option<&'static Path> {
    None
}

pub(crate) fn available() -> bool {
    executable().is_some()
}

fn arguments(status: &FriendStatus, host_id: &str, server_id: &str) -> Option<[String; 2]> {
    let host = status.hosts.iter().find(|host| host.id == host_id)?;
    let ip = host.loopback.parse::<Ipv4Addr>().ok()?;
    if host.state != SessionState::Online || !matches!(ip.octets(), [127, 0, 0, 1..=254]) {
        return None;
    }

    let mut servers = host.servers.iter().filter(|server| server.id == server_id);
    let server = servers.next()?;
    let address = format!("{ip}:{GAME_PORT}");
    // UDP-Server haben normalerweise den Status „unbekannt“.
    if servers.next().is_some()
        || server.profile_id != "factorio"
        || server.ports != [PortSpec::udp(GAME_PORT)]
        || server.status == ServerStatus::Offline
        || !server.conflicts.is_empty()
        || server.address != address
    {
        return None;
    }
    Some(["--mp-connect".into(), address])
}

pub(crate) fn start(
    status: &FriendStatus,
    host_id: &str,
    server_id: &str,
) -> Result<(), CommandError> {
    let args = arguments(status, host_id, server_id).ok_or_else(|| {
        CommandError::invalid(
            "Der direkte Beitritt ist gerade nicht möglich. Prüfe die Verbindung zum Host.",
        )
    })?;
    let game = executable().ok_or_else(|| {
        CommandError::failed(
            "Factorio wurde nicht gefunden. Starte das Spiel selbst und kopiere die Adresse.",
        )
    })?;
    let mut command = Command::new(game);
    if let Some(dir) = game.parent() {
        command.current_dir(dir);
    }
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|_| {
            CommandError::failed(
                "Der Start ist fehlgeschlagen. Öffne Factorio selbst und kopiere die Adresse.",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gametunnel_core::friend::{HostView, ServerView};

    fn connected() -> FriendStatus {
        FriendStatus {
            name: "Alex".into(),
            hosts: vec![HostView {
                app_version: None,
                id: "host".into(),
                name: "Sam".into(),
                state: SessionState::Online,
                loopback: "127.0.0.2".into(),
                loopback_fallback: false,
                web_invites: vec![],
                path: None,
                servers: vec![ServerView {
                    id: "game".into(),
                    name: "Fabrik".into(),
                    profile_id: "factorio".into(),
                    hint: "Hinweis des Hosts".into(),
                    status: ServerStatus::Unknown,
                    address: "127.0.0.2:34197".into(),
                    ports: vec![PortSpec::udp(34197)],
                    conflicts: vec![],
                }],
            }],
        }
    }

    #[test]
    fn udp_status_unknown_is_playable_on_the_current_loopback() {
        let mut status = connected();
        for ip in ["127.0.0.2", "127.0.0.1"] {
            let target = format!("{ip}:34197");
            status.hosts[0].loopback = ip.into();
            status.hosts[0].servers[0].address = target.clone();
            assert_eq!(
                arguments(&status, "host", "game"),
                Some(["--mp-connect".into(), target])
            );
        }
    }

    #[test]
    fn requires_a_unique_active_selection() {
        let mut status = connected();
        assert!(arguments(&status, "other", "game").is_none());
        assert!(arguments(&status, "host", "other").is_none());
        status.hosts[0].state = SessionState::Connecting;
        assert!(arguments(&status, "host", "game").is_none());
        status.hosts[0].state = SessionState::Online;
        let servers = &mut status.hosts[0].servers;
        servers.push(servers[0].clone());
        assert!(arguments(&status, "host", "game").is_none());
    }

    #[test]
    fn rejects_nonlocal_or_invalid_destinations() {
        let mut status = connected();
        for ip in ["192.0.2.1", "::1", "localhost", "127.0.0.2:42"] {
            status.hosts[0].loopback = ip.into();
            status.hosts[0].servers[0].address = format!("{ip}:34197");
            assert!(arguments(&status, "host", "game").is_none());
        }
    }

    #[test]
    fn requires_a_reachable_standard_factorio_server() {
        fn rejected(change: impl FnOnce(&mut ServerView)) {
            let mut status = connected();
            change(&mut status.hosts[0].servers[0]);
            assert!(arguments(&status, "host", "game").is_none());
        }
        rejected(|s| s.profile_id = "custom".into());
        rejected(|s| s.status = ServerStatus::Offline);
        rejected(|s| s.conflicts.push("Port belegt".into()));
        rejected(|s| s.ports = vec![PortSpec::tcp(34197)]);
        rejected(|s| s.ports = vec![PortSpec::udp(1234)]);
        rejected(|s| s.ports.push(PortSpec::udp(1234)));
        rejected(|s| s.address = "127.0.0.3:34197".into());
    }
}
