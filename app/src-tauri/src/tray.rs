//! Symbol im Infobereich. Die Farbe zeigt den Zustand, der Tooltip die Details.

use gametunnel_core::friend::{FriendStatus, SessionState};
use gametunnel_core::host::HostStatus;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Runtime};

const TRAY_ID: &str = "main";
const ICON_SIZE: u32 = 32;

/// Was das Symbol zeigt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayLevel {
    /// Nichts aktiv: grau.
    Idle,
    /// Hostet oder mit einem Host verbunden, der gerade hostet: grün.
    Active,
    /// Braucht Aufmerksamkeit (Passwort fehlt, Host weist ab): orange.
    Attention,
}

impl TrayLevel {
    fn rgb(self) -> [u8; 3] {
        match self {
            Self::Idle => [0x8a, 0x8f, 0x98],
            Self::Active => [0x35, 0xc2, 0x6d],
            Self::Attention => [0xe1, 0x90, 0x00],
        }
    }
}

pub fn level(host: &HostStatus, friend: &FriendStatus) -> TrayLevel {
    let host_incomplete = host.enabled
        && (!host.has_password
            || (host.servers.is_empty() && host.web_games.is_empty())
            || host.target_ip.is_none());
    let friend_blocked = friend.hosts.iter().any(|h| {
        matches!(
            h.state,
            SessionState::NeedsPassword { .. } | SessionState::Blocked { .. }
        )
    });
    if host_incomplete || friend_blocked {
        TrayLevel::Attention
    } else if host.enabled || friend.hosts.iter().any(|h| h.state == SessionState::Online) {
        TrayLevel::Active
    } else {
        TrayLevel::Idle
    }
}

pub fn tooltip(host: &HostStatus, friend: &FriendStatus) -> String {
    let mut parts = Vec::new();
    if host.enabled && host.target_ip.is_none() {
        parts.push("Hosten pausiert, keine LAN-Adresse".to_owned());
    } else if host.enabled {
        let online = host.friends.iter().filter(|f| f.online).count();
        parts.push(match online {
            0 => "hostet".to_owned(),
            1 => "hostet, 1 Freund online".to_owned(),
            n => format!("hostet, {n} Freunde online"),
        });
    }
    if !friend.hosts.is_empty() {
        let online = friend
            .hosts
            .iter()
            .filter(|h| h.state == SessionState::Online)
            .count();
        parts.push(format!(
            "verbunden mit {online} von {} Hosts",
            friend.hosts.len()
        ));
    }
    if parts.is_empty() {
        "GameTunnel".to_owned()
    } else {
        format!("GameTunnel – {}", parts.join(" · "))
    }
}

/// Ring als Tunnel, bei Aktivität mit Licht in der Mitte.
pub fn icon(level: TrayLevel) -> Image<'static> {
    let [r, g, b] = level.rgb();
    let center = (ICON_SIZE as f32 - 1.0) / 2.0;
    let mut rgba = Vec::with_capacity((ICON_SIZE * ICON_SIZE * 4) as usize);
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let d = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            let ring = coverage(15.0 - d) * coverage(d - 9.5);
            let light = if level == TrayLevel::Idle {
                0.0
            } else {
                coverage(5.0 - d)
            };
            let alpha = ring.max(light);
            rgba.extend_from_slice(&[r, g, b, (alpha * 255.0).round() as u8]);
        }
    }
    Image::new_owned(rgba, ICON_SIZE, ICON_SIZE)
}

/// Kantenglättung: Anteil eines Pixels innerhalb einer Kante.
fn coverage(distance_inside: f32) -> f32 {
    (distance_inside + 0.5).clamp(0.0, 1.0)
}

pub fn create<R: Runtime>(
    app: &AppHandle<R>,
    on_show: fn(&AppHandle<R>),
    on_quit: fn(&AppHandle<R>),
) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Fenster öffnen", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Beenden", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon(TrayLevel::Idle))
        .tooltip("GameTunnel")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => on_show(app),
            "quit" => on_quit(app),
            _ => {}
        })
        .on_tray_icon_event(move |tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                on_show(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

pub fn update<R: Runtime>(app: &AppHandle<R>, host: &HostStatus, friend: &FriendStatus) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_icon(Some(icon(level(host, friend))));
        let _ = tray.set_tooltip(Some(tooltip(host, friend)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gametunnel_core::control::{ServerInfo, ServerStatus};
    use gametunnel_core::friend::HostView;
    use gametunnel_core::host::FriendView;

    fn host(enabled: bool, has_password: bool, servers: usize, online: usize) -> HostStatus {
        HostStatus {
            host_id: "h".into(),
            enabled,
            name: "Alex".into(),
            has_password,
            target_ip: Some("192.0.2.1".into()),
            target_ip_fixed: false,
            web_games: vec![],
            servers: (0..servers)
                .map(|i| ServerInfo {
                    id: format!("s{i}"),
                    name: "Spiel".into(),
                    profile_id: "minecraft".into(),
                    hint: String::new(),
                    ports: vec![],
                    status: ServerStatus::Online,
                })
                .collect(),
            friends: (0..online)
                .map(|i| FriendView {
                    app_version: None,
                    id: format!("f{i}"),
                    name: "Max".into(),
                    online: true,
                    web_supported: true,
                    path: None,
                })
                .collect(),
        }
    }

    fn friend(states: Vec<SessionState>) -> FriendStatus {
        FriendStatus {
            name: "Max".into(),
            hosts: states
                .into_iter()
                .map(|state| HostView {
                    app_version: None,
                    id: "h".into(),
                    name: "Alex".into(),
                    state,
                    loopback: "127.0.0.2".into(),
                    loopback_fallback: false,
                    web_invites: vec![],
                    path: None,
                    servers: vec![],
                })
                .collect(),
        }
    }

    #[test]
    fn idle_when_nothing_runs() {
        assert_eq!(
            level(&host(false, false, 0, 0), &friend(vec![])),
            TrayLevel::Idle
        );
        // Ein Freund, der nur online ist, macht das Symbol nicht dauerhaft grün.
        assert_eq!(
            level(
                &host(false, false, 0, 1),
                &friend(vec![SessionState::Present])
            ),
            TrayLevel::Idle
        );
    }

    #[test]
    fn no_lan_address_pauses_hosting() {
        let mut h = host(true, true, 1, 0);
        h.target_ip = None;
        assert_eq!(level(&h, &friend(vec![])), TrayLevel::Attention);
        assert!(tooltip(&h, &friend(vec![])).contains("pausiert"));
    }

    #[test]
    fn active_when_hosting_or_connected() {
        assert_eq!(
            level(&host(true, true, 1, 0), &friend(vec![])),
            TrayLevel::Active
        );
        assert_eq!(
            level(
                &host(false, false, 0, 0),
                &friend(vec![SessionState::Online])
            ),
            TrayLevel::Active
        );
    }

    #[test]
    fn attention_when_hosting_without_password_or_asked_for_one() {
        assert_eq!(
            level(&host(true, false, 1, 0), &friend(vec![])),
            TrayLevel::Attention
        );
        let asked = SessionState::NeedsPassword {
            reason: "Passwort falsch".into(),
        };
        assert_eq!(
            level(&host(false, false, 0, 0), &friend(vec![asked])),
            TrayLevel::Attention
        );
    }

    #[test]
    fn tooltip_counts_friends_and_hosts() {
        let text = tooltip(
            &host(true, true, 1, 2),
            &friend(vec![SessionState::Online, SessionState::Connecting]),
        );
        assert_eq!(
            text,
            "GameTunnel – hostet, 2 Freunde online · verbunden mit 1 von 2 Hosts"
        );
        assert_eq!(
            tooltip(&host(false, false, 0, 0), &friend(vec![])),
            "GameTunnel"
        );
    }

    #[test]
    fn icon_has_transparent_corners_and_colored_ring() {
        let image = icon(TrayLevel::Active);
        assert_eq!((image.width(), image.height()), (ICON_SIZE, ICON_SIZE));
        let px = |x: u32, y: u32| {
            let i = ((y * ICON_SIZE + x) * 4) as usize;
            image.rgba()[i..i + 4].to_vec()
        };
        assert_eq!(px(0, 0)[3], 0, "Ecke durchsichtig");
        assert_eq!(px(16, 3), vec![0x35, 0xc2, 0x6d, 255], "Ring grün");
        assert_eq!(px(16, 16)[3], 255, "Licht in der Mitte");
    }
}
