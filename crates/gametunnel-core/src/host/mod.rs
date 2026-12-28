//! Host-Dienst: nimmt Freunde an, prüft die Anmeldung, schickt die
//! Server-Liste und leitet freigegebene Ports weiter.

pub mod limiter;
mod relay_test;
mod stream;

pub use stream::StreamSettings;

use std::collections::{BTreeSet, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId};
use serde::Serialize;
use thiserror::Error;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, watch};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::auth::{AuthError, HostAuth, derive_password_key};
use crate::chat::Chat;
use crate::config::{
    Allowlist, ConfigDir, ConfigError, HostConfig, ServerConfig, load_toml, save_toml,
};
use crate::control::{
    DenyReason, FriendMessage, HelloAuth, HostMessage, PROTOCOL_VERSION, ServerInfo, ServerStatus,
    read_message, write_message,
};
use crate::couch::{CouchMode, Session as CouchSession, StreamFps, StreamResolution};
use crate::forward::host::{HostForwarder, PortGrants};
use crate::net::{lan_ip, tcp_port_open};
use crate::paths::{PathSnapshot, current_path, watch_path_switches};
use crate::profile::{CUSTOM_PROFILE_ID, PortSpec, Protocol, find_builtin};
use crate::query::{query_port, satisfactory_responds};
use crate::web::{
    HostedGame, MAX_WEB_GAMES, WebError, WebGame, WebGrant, WebLocalAccess, WebTarget,
};
use crate::wire::StreamKind;
use limiter::{Attempt, AttemptLimiter};

const LOGIN_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_LOGINS: usize = 32;
const PROBE_EVERY: Duration = Duration::from_secs(5);
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
const FAILURE_DELAY: Duration = Duration::from_secs(1);
const MAX_NAME_LEN: usize = 32;
pub(crate) const MAX_SERVERS: usize = 20;
pub(crate) const MAX_PORTS: usize = 128;

/// Fehlercode beim Schließen: Freund entfernt.
pub(crate) const CLOSE_REMOVED: VarInt = VarInt::from_u32(10);
/// Fehlercode beim Schließen: abgewiesen.
const CLOSE_DENIED: VarInt = VarInt::from_u32(11);
/// Fehlercode beim Schließen: App beendet oder neue Verbindung desselben Freundes.
const CLOSE_REPLACED: VarInt = VarInt::from_u32(12);
/// Fehlercode beim Schließen: Hosten umgeschaltet. Der Freund kommt sofort wieder.
pub(crate) const CLOSE_SWITCHED: VarInt = VarInt::from_u32(13);

/// Fehler bei Änderungen durch den Nutzer.
#[derive(Debug, Error)]
pub enum HostError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Auth(#[from] AuthError),
    #[error("unbekanntes Spielprofil „{0}“")]
    UnknownProfile(String),
    #[error("ein eigener Server braucht mindestens einen Port")]
    NoPorts,
    #[error("{port} wird schon von „{server}“ benutzt")]
    PortInUse { port: PortSpec, server: String },
    #[error("höchstens {MAX_SERVERS} Server")]
    TooManyServers,
    #[error("Server nicht gefunden")]
    UnknownServer,
    #[error("Name ist leer")]
    EmptyName,
    #[error(
        "Bitte eine gültige Adresse des Spielservers im Heimnetz angeben. Loopback-Adressen wie 127.0.0.1 sind gesperrt."
    )]
    InvalidTarget,
    #[error(
        "Keine LAN-Adresse gefunden. Bitte die Netzwerkverbindung oder die Adresse des Spielservers prüfen."
    )]
    MissingTarget,
    #[error("höchstens {MAX_PORTS} verschiedene Ports pro Host, Port 0 ist ungültig")]
    InvalidPorts,
}

/// Zustand des Hosts für die Oberfläche.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostStatus {
    pub host_id: String,
    pub enabled: bool,
    pub name: String,
    pub has_password: bool,
    /// Adresse, über die der Host die Spielserver erreicht.
    pub target_ip: Option<String>,
    /// Die Adresse ist fest eingestellt, sonst die LAN-Adresse dieses PCs.
    pub target_ip_fixed: bool,
    pub servers: Vec<ServerInfo>,
    pub web_games: Vec<WebGame>,
    pub friends: Vec<FriendView>,
}

/// Ein Freund aus Sicht des Hosts.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FriendView {
    pub id: String,
    pub name: String,
    /// Die App des Freundes ist verbunden, auch wenn dieser Host gerade nicht hostet.
    pub online: bool,
    pub web_supported: bool,
    pub path: Option<PathSnapshot>,
    pub app_version: Option<String>,
}

/// Der Host-Dienst. Günstig zu klonen.
#[derive(Clone)]
pub struct HostService {
    inner: Arc<Inner>,
}

struct Inner {
    runtime: tokio::runtime::Handle,
    chat: Chat,
    endpoint: Endpoint,
    dir: ConfigDir,
    access: Mutex<Access>,
    limiter: Mutex<AttemptLimiter>,
    allowed_ports: PortGrants,
    probe_changed: Notify,
    servers: watch::Sender<Vec<ServerInfo>>,
    status: watch::Sender<HostStatus>,
    shutdown: CancellationToken,
}

/// Dieselbe Sperre schützt jede Freigabe und das Eintragen der Sitzung.
/// Keine Netzwerkanfrage hält sie über einen Wartepunkt hinweg.
struct Access {
    config: HostConfig,
    allowlist: Allowlist,
    sessions: HashMap<EndpointId, Session>,
    self_invite: relay_test::SelfInvite,
    web_games: Vec<HostedGame>,
    target: Option<IpAddr>,
    revision: u64,
}

impl Access {
    fn disconnect_all(&mut self, code: VarInt) {
        self.revision += 1;
        for (_, session) in self.sessions.drain() {
            session.close(code, b"hosting changed");
        }
    }

    /// Ziel der Freigaben, `None` solange nicht gehostet wird. Jeder Wechsel
    /// trennt alle Sitzungen, deshalb gilt der Wert für ihre ganze Dauer.
    fn hosting_target(&self) -> Option<IpAddr> {
        self.target.filter(|_| self.config.enabled)
    }

    fn web_session(&self, id: &EndpointId) -> Result<&Session, WebError> {
        // Eine Sitzung allein genügt nicht: Ohne Hosten zeigt sie nur, wer da ist.
        if self.hosting_target().is_none() {
            return Err(WebError::NotHosting);
        }
        let session = self
            .sessions
            .get(id)
            .filter(|s| !s.removed.is_cancelled() && s.conn.close_reason().is_none())
            .ok_or(WebError::Offline)?;
        if !session.web_supported {
            return Err(WebError::Unsupported);
        }
        Ok(session)
    }

    fn revoke_game(&self, id: &str) {
        for session in self.sessions.values() {
            session.replace_grant(id, None);
        }
    }

    fn check_guest(&self, game: &HostedGame, guest: &EndpointId) -> Result<(), WebError> {
        if matches!(game.info.couch, Some(CouchMode::Window | CouchMode::Pong))
            && (self.self_invite.blocks(guest)
                || self.sessions.iter().any(|(id, other)| {
                    id != guest
                        && other
                            .grants
                            .borrow()
                            .iter()
                            .any(|g| g.game_id == game.info.id && !g.cancel.is_cancelled())
                }))
        {
            return Err(WebError::GuestBusy);
        }
        Ok(())
    }

    /// Ohne Hosten kommen nur gespeicherte Freunde herein, und nur zum Anzeigen,
    /// wer online ist. Neue Freunde brauchen einen Host, der gerade hostet.
    fn admits(&self, id: &EndpointId, presence_supported: bool) -> bool {
        self.hosting_target().is_some() || (presence_supported && self.allowlist.contains(id))
    }

    /// Gibt das Ziel der Freigaben zurück, `None` für eine Sitzung ohne Freigaben.
    fn check_login(&self, login: &Login, id: &EndpointId) -> Result<Option<IpAddr>, DenyReason> {
        let target = self.hosting_target();
        if !self.admits(id, login.presence_supported)
            || (target.is_none() && login.confirm.is_some())
        {
            return Err(DenyReason::NotHosting);
        }
        if (login.confirm.is_some() && login.revision != self.revision)
            || (login.confirm.is_none() && !self.allowlist.contains(id))
        {
            return Err(DenyReason::PasswordRequired);
        }
        Ok(target)
    }
}

struct Session {
    name: String,
    app_version: Option<String>,
    conn: Connection,
    web_supported: bool,
    grants: watch::Sender<Vec<WebGrant>>,
    removed: CancellationToken,
    path: Option<PathSnapshot>,
}

impl Session {
    /// Für dieses Spiel hat ein Freund höchstens eine aktive Einladung.
    fn replace_grant(&self, game_id: &str, grant: Option<WebGrant>) {
        self.grants.send_if_modified(|grants| {
            let old = grants.iter().position(|g| g.game_id == game_id);
            if let Some(index) = old {
                grants.remove(index).cancel.cancel();
            }
            if let Some(grant) = grant {
                grants.push(grant);
                return true;
            }
            old.is_some()
        });
    }

    fn close(self, code: VarInt, reason: &[u8]) {
        self.removed.cancel();
        self.conn.close(code, reason);
    }
}

fn valid_target(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    !ip.is_loopback()
        && !ip.is_unspecified()
        && !ip.is_multicast()
        && !matches!(ip, IpAddr::V4(v4) if v4.is_broadcast() || v4.octets()[0] == 0)
}

fn resolve_target(fixed: Option<IpAddr>) -> Option<IpAddr> {
    fixed
        .or_else(|| lan_ip().ok())
        .filter(|ip| valid_target(*ip))
}

fn validate_servers(servers: &[ServerConfig]) -> Result<(), HostError> {
    if servers.len() > MAX_SERVERS {
        return Err(HostError::TooManyServers);
    }
    if servers.iter().any(|server| server.ports.is_empty()) {
        return Err(HostError::NoPorts);
    }
    let count: usize = servers.iter().map(|s| s.ports.len()).sum();
    if count > MAX_PORTS || servers.iter().flat_map(|s| &s.ports).any(|p| p.port == 0) {
        return Err(HostError::InvalidPorts);
    }
    Ok(())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl HostService {
    /// Lädt die Einstellungen und startet Annahme und Statusprüfung.
    ///
    /// Der Endpoint muss das GameTunnel-ALPN annehmen.
    pub fn start(endpoint: Endpoint, dir: ConfigDir) -> Result<Self, HostError> {
        let chat = Chat::new(dir.clone(), false);
        Self::start_with_chat(endpoint, dir, chat)
    }

    pub(crate) fn start_with_chat(
        endpoint: Endpoint,
        dir: ConfigDir,
        chat: Chat,
    ) -> Result<Self, HostError> {
        let config = dir.load_host()?;
        validate_servers(&config.servers)?;
        // Ein früher gespeichertes Loopback-Ziel bleibt gesperrt. Die App
        // startet trotzdem, damit es sich in den Einstellungen korrigieren lässt.
        let allowlist: Allowlist = load_toml(&dir.allowlist())?;
        let initial = HostStatus {
            host_id: endpoint.id().to_string(),
            enabled: config.enabled,
            name: config.name.clone(),
            has_password: config.password_key.is_some(),
            target_ip: None,
            target_ip_fixed: config.target_ip.is_some(),
            servers: Vec::new(),
            web_games: Vec::new(),
            friends: Vec::new(),
        };
        let inner = Arc::new(Inner {
            runtime: tokio::runtime::Handle::current(),
            chat,
            endpoint,
            dir,
            access: Mutex::new(Access {
                target: resolve_target(config.target_ip),
                config,
                allowlist,
                sessions: HashMap::new(),
                self_invite: Default::default(),
                web_games: Vec::new(),
                revision: 0,
            }),
            limiter: Mutex::new(AttemptLimiter::default()),
            allowed_ports: PortGrants::default(),
            probe_changed: Notify::new(),
            servers: watch::channel(Vec::new()).0,
            status: watch::channel(initial).0,
            shutdown: CancellationToken::new(),
        });
        inner.servers_changed(&lock(&inner.access), None);
        tokio::spawn(accept_loop(inner.clone()));
        tokio::spawn(probe_loop(inner.clone()));
        Ok(Self { inner })
    }

    /// Beobachtet den Zustand für die Oberfläche.
    pub fn status(&self) -> watch::Receiver<HostStatus> {
        self.inner.status.subscribe()
    }

    pub fn snapshot(&self) -> HostStatus {
        self.inner.status.borrow().clone()
    }

    /// Hosten an- oder ausschalten. Aus beendet alle Freigaben. Gespeicherte
    /// Freunde verbinden sich danach neu und sehen nur noch, dass der Host da ist.
    pub fn set_enabled(&self, enabled: bool) -> Result<(), HostError> {
        self.inner.update_config(|c| {
            if enabled && resolve_target(c.target_ip).is_none() {
                return Err(if c.target_ip.is_some() {
                    HostError::InvalidTarget
                } else {
                    HostError::MissingTarget
                });
            }
            c.enabled = enabled;
            Ok(())
        })
    }

    pub fn set_name(&self, name: &str) -> Result<(), HostError> {
        let name = clean_name(name).ok_or(HostError::EmptyName)?;
        self.inner.update_config(|c| {
            c.name = name;
            c.name_chosen = true;
            Ok(())
        })
    }

    /// Legt das Passwort fest. Freunde in der Allowlist bleiben drin.
    pub fn set_password(&self, password: &str) -> Result<(), HostError> {
        let key = derive_password_key(&self.inner.endpoint.id(), password)?;
        self.inner.update_config(|c| {
            c.password_key = Some(key);
            Ok(())
        })
    }

    /// Feste Adresse des Spielservers, `None` für die LAN-Adresse.
    pub fn set_target_ip(&self, ip: Option<IpAddr>) -> Result<(), HostError> {
        if ip.is_some_and(|ip| !valid_target(ip)) {
            return Err(HostError::InvalidTarget);
        }
        self.inner.update_config(|c| {
            c.target_ip = ip;
            Ok(())
        })
    }

    /// Fügt einen Server hinzu. Für eingebaute Profile kommen die Ports aus
    /// dem Profil, für `custom` aus `ports`.
    pub fn add_server(
        &self,
        name: Option<&str>,
        profile_id: &str,
        ports: Vec<PortSpec>,
    ) -> Result<ServerConfig, HostError> {
        let (default_name, ports) = if profile_id == CUSTOM_PROFILE_ID {
            if ports.is_empty() {
                return Err(HostError::NoPorts);
            }
            ("Eigener Server".to_owned(), ports)
        } else {
            let profile = find_builtin(profile_id)
                .ok_or_else(|| HostError::UnknownProfile(profile_id.to_owned()))?;
            (profile.name, profile.ports)
        };
        let name = name.and_then(clean_name).unwrap_or(default_name);
        self.inner.update_config(|config| {
            if config.servers.len() >= MAX_SERVERS {
                return Err(HostError::TooManyServers);
            }
            for existing in &config.servers {
                if let Some(port) = ports.iter().find(|p| existing.ports.contains(p)) {
                    return Err(HostError::PortInUse {
                        port: *port,
                        server: existing.name.clone(),
                    });
                }
            }
            let server = ServerConfig {
                id: next_server_id(&config.servers),
                name,
                profile_id: profile_id.to_owned(),
                ports,
            };
            config.servers.push(server.clone());
            Ok(server)
        })
    }

    pub fn remove_server(&self, id: &str) -> Result<(), HostError> {
        self.inner.update_config(|config| {
            let before = config.servers.len();
            config.servers.retain(|s| s.id != id);
            if config.servers.len() == before {
                return Err(HostError::UnknownServer);
            }
            Ok(())
        })
    }

    /// Merkt sich das Spiel nur lokal. Noch hat kein Freund Zugriff.
    pub fn add_web_game(&self, name: &str, target: SocketAddr) -> Result<(), WebError> {
        let game = HostedGame::new(name, target)?;
        let mut access = self.game_access()?;
        if access
            .web_games
            .iter()
            .any(|g| matches!(&g.target,WebTarget::Http(addr) if *addr==target))
        {
            return Err(WebError::Duplicate);
        }
        access.web_games.push(game);
        self.inner.refresh_status(&access);
        Ok(())
    }

    fn game_access(&self) -> Result<MutexGuard<'_, Access>, WebError> {
        let access = lock(&self.inner.access);
        if self.inner.shutdown.is_cancelled() {
            return Err(WebError::UnknownGame);
        }
        if access.web_games.len() >= MAX_WEB_GAMES {
            return Err(WebError::TooManyGames);
        }
        Ok(access)
    }

    pub fn add_couch(&self, session: CouchSession) -> Result<(), WebError> {
        if session.mode() == CouchMode::Split {
            return Err(WebError::InvalidSeats);
        }
        self.start_couch(session)
    }

    pub fn add_split(&self, session: CouchSession) -> Result<(), WebError> {
        if session.mode() != CouchMode::Split || session.split_guests().next().is_none() {
            return Err(WebError::InvalidSeats);
        }
        self.start_couch(session)
    }

    fn start_couch(&self, room: CouchSession) -> Result<(), WebError> {
        let mut access = self.game_access()?;
        if room.stopped() {
            return Err(WebError::UnknownGame);
        }
        if access.web_games.iter().any(|g| g.info.couch.is_some()) {
            return Err(WebError::CouchBusy);
        }

        // Ein Platz legt nur den Bildausschnitt fest. Zugriff auf diese Runde
        // bekommt auch ein zugeteilter Gast erst nach einer Einladung.
        for id in room.split_guests() {
            if !access.self_invite.matches(id) {
                access.web_session(id)?;
            }
        }
        let game = HostedGame::couch(room.clone())?;
        let id = game.info.id.clone();
        let stop = room.cancellation();
        access.web_games.push(game);
        self.inner.refresh_status(&access);
        drop(access);

        if room.mode() == CouchMode::Pong {
            room.start_pong();
        }
        // Auch bei einem Aufnahme- oder Treiberfehler alle Einladungen
        // zurückziehen. Den Fehler kann der Host bis zum Beenden lesen.
        let inner = Arc::downgrade(&self.inner);
        self.inner.runtime.spawn(async move {
            stop.cancelled().await;
            if let Some(inner) = inner.upgrade() {
                lock(&inner.access).revoke_game(&id);
            }
        });
        Ok(())
    }

    pub fn set_couch_resolution(
        &self,
        id: &str,
        resolution: StreamResolution,
    ) -> Result<(), WebError> {
        self.update_couch(id, |room, info| {
            if room.mode() == CouchMode::Pong {
                return Err(WebError::UnknownGame);
            }
            room.set_resolution(resolution);
            info.resolution = Some(resolution);
            Ok(())
        })
    }

    pub fn set_couch_fps(&self, id: &str, fps: StreamFps) -> Result<(), WebError> {
        self.update_couch(id, |room, info| {
            room.set_fps(fps);
            info.fps = Some(fps);
            Ok(())
        })
    }

    /// Die laufende Runde behält dieselben Einladungen, Bildrechte und Controller.
    fn update_couch(
        &self,
        id: &str,
        update: impl FnOnce(&CouchSession, &mut WebGame) -> Result<(), WebError>,
    ) -> Result<(), WebError> {
        let mut access = lock(&self.inner.access);
        let game = access
            .web_games
            .iter_mut()
            .find(|g| g.info.id == id)
            .ok_or(WebError::UnknownGame)?;
        let WebTarget::Couch(room) = &game.target else {
            return Err(WebError::UnknownGame);
        };
        if room.stopped() {
            return Err(WebError::UnknownGame);
        }
        update(room, &mut game.info)?;
        self.inner.refresh_status(&access);
        Ok(())
    }

    pub fn couch_status(&self, id: &str) -> Result<String, WebError> {
        let access = lock(&self.inner.access);
        match access
            .web_games
            .iter()
            .find(|g| g.info.id == id)
            .map(|g| &g.target)
        {
            Some(WebTarget::Couch(room)) => Ok(room.status()),
            _ => Err(WebError::UnknownGame),
        }
    }

    /// Nur Browser-Spiele und Pong laufen auch beim Host im Browser.
    pub fn local_web_game(&self, id: &str) -> Result<WebLocalAccess, WebError> {
        lock(&self.inner.access)
            .web_games
            .iter()
            .find(|g| g.info.id == id)
            .filter(|g| match &g.target {
                WebTarget::Http(_) => true,
                WebTarget::Couch(room) => room.mode() == CouchMode::Pong && !room.stopped(),
            })
            .map(HostedGame::local_access)
            .ok_or(WebError::UnknownGame)
    }

    /// Beendet laufende Übertragungen und entfernt alle Einladungen zum Spiel.
    pub fn remove_web_game(&self, id: &str) -> Result<(), WebError> {
        let mut access = lock(&self.inner.access);
        let Some(index) = access.web_games.iter().position(|g| g.info.id == id) else {
            return Err(WebError::UnknownGame);
        };
        access.web_games.remove(index);
        access.revoke_game(id);
        self.inner.refresh_status(&access);
        Ok(())
    }

    /// Ersetzt nur die Einladung dieses Freundes zu diesem Spiel.
    pub fn invite_web_game(&self, friend_id: &EndpointId, game_id: &str) -> Result<(), WebError> {
        let access = lock(&self.inner.access);
        let game = access
            .web_games
            .iter()
            .find(|g| g.info.id == game_id)
            .ok_or(WebError::UnknownGame)?;
        let session = access.web_session(friend_id)?;
        access.check_guest(game, friend_id)?;
        let mut grant = game.grant(friend_id, &session.removed)?;
        if let WebTarget::Couch(room) = &mut grant.target {
            room.attach_viewer(crate::couch::ViewerContext::guest(session.conn.clone()));
        }
        session.replace_grant(game_id, Some(grant));
        Ok(())
    }

    /// Entfernt einen Freund aus der Allowlist und trennt ihn.
    pub fn remove_friend(&self, id: &EndpointId) -> Result<(), HostError> {
        let mut access = lock(&self.inner.access);
        let mut list = access.allowlist.clone();
        if !list.remove(id) {
            return Ok(());
        }
        save_toml(&self.inner.dir.allowlist(), &list)?;
        access.allowlist = list;
        access.revision += 1;
        if let Some(session) = access.sessions.remove(id) {
            session.close(CLOSE_REMOVED, b"removed");
        }
        self.inner.refresh_status(&access);
        Ok(())
    }

    /// Beendet Annahme und Statusprüfung und trennt alle Freunde.
    pub fn shutdown(&self) {
        self.inner.shutdown.cancel();
        let mut access = lock(&self.inner.access);
        access.disconnect_all(CLOSE_REPLACED);
        access.web_games.clear();
        self.inner.allowed_ports.replace(BTreeSet::new());
        self.inner.refresh_status(&access);
    }
}

pub(crate) fn clean_name(name: &str) -> Option<String> {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_LEN)
        .collect();
    (!name.is_empty()).then_some(name)
}

fn next_server_id(servers: &[ServerConfig]) -> String {
    (1..)
        .map(|n| format!("s{n}"))
        .find(|id| !servers.iter().any(|s| &s.id == id))
        .expect("unendlich viele Kandidaten")
}

impl Inner {
    fn update_config<T>(
        &self,
        change: impl FnOnce(&mut HostConfig) -> Result<T, HostError>,
    ) -> Result<T, HostError> {
        let mut access = lock(&self.access);
        let mut config = access.config.clone();
        let result = change(&mut config)?;
        validate_servers(&config.servers)?;
        let target = resolve_target(config.target_ip);
        if config.enabled
            && target.is_none()
            && (!access.config.enabled || config.target_ip != access.config.target_ip)
        {
            return Err(HostError::MissingTarget);
        }
        save_toml(&self.dir.host(), &config)?;
        if access.config.password_key != config.password_key {
            access.revision += 1;
        }
        if config.enabled != access.config.enabled || target != access.target {
            access.disconnect_all(CLOSE_SWITCHED);
        }
        // Jede laufende Koop-Runde beenden. Browser-Spiele bleiben gemerkt.
        if access.config.enabled && !config.enabled {
            access.web_games.retain(|game| game.info.couch.is_none());
        }
        if target != access.target || config.servers != access.config.servers {
            self.probe_changed.notify_one();
        }
        access.target = target;
        access.config = config;
        self.servers_changed(&access, None);
        Ok(result)
    }

    /// Baut die Server-Liste neu. `statuses` überschreibt den Status je Server-ID.
    fn servers_changed(&self, access: &Access, statuses: Option<&HashMap<String, ServerStatus>>) {
        let config = &access.config;
        let previous = self.servers.borrow().clone();
        let servers: Vec<ServerInfo> = config
            .servers
            .iter()
            .map(|s| {
                let status = if access.target.is_none() {
                    ServerStatus::Offline
                } else {
                    statuses
                        .and_then(|m| m.get(&s.id).copied())
                        .or_else(|| previous.iter().find(|p| p.id == s.id).map(|p| p.status))
                        .unwrap_or_else(|| initial_status(&s.ports))
                };
                server_info(s, status)
            })
            .collect();
        let ports: BTreeSet<PortSpec> =
            if config.enabled && access.target.is_some() && !self.shutdown.is_cancelled() {
                config
                    .servers
                    .iter()
                    .flat_map(|s| s.ports.iter().copied())
                    .collect()
            } else {
                BTreeSet::new()
            };
        self.allowed_ports.replace(ports);
        self.servers.send_if_modified(|current| {
            let changed = *current != servers;
            *current = servers;
            changed
        });
        self.refresh_status(access);
    }

    fn refresh_status(&self, access: &Access) {
        let config = &access.config;
        let mut friends: Vec<FriendView> = access
            .allowlist
            .friends
            .iter()
            .map(|f| {
                let session = access.sessions.get(&f.id);
                FriendView {
                    id: f.id.to_string(),
                    name: session.map_or_else(|| f.name.clone(), |s| s.name.clone()),
                    online: session.is_some(),
                    web_supported: session.is_some_and(|s| s.web_supported),
                    path: session.and_then(|s| s.path.clone()),
                    app_version: session.and_then(|s| s.app_version.clone()),
                }
            })
            .collect();
        friends.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));

        let status = HostStatus {
            host_id: self.endpoint.id().to_string(),
            enabled: config.enabled,
            name: config.name.clone(),
            has_password: config.password_key.is_some(),
            target_ip: access.target.map(|ip| ip.to_string()),
            target_ip_fixed: config.target_ip.is_some(),
            servers: self.servers.borrow().clone(),
            web_games: access.web_games.iter().map(|g| g.info.clone()).collect(),
            friends,
        };
        self.status.send_if_modified(|current| {
            let changed = *current != status;
            *current = status;
            changed
        });
    }
}

fn initial_status(ports: &[PortSpec]) -> ServerStatus {
    if ports.iter().any(|p| p.protocol == Protocol::Tcp) {
        ServerStatus::Offline
    } else {
        ServerStatus::Unknown
    }
}

fn server_info(server: &ServerConfig, status: ServerStatus) -> ServerInfo {
    let hint = find_builtin(&server.profile_id)
        .map(|p| p.hint)
        .unwrap_or_else(|| crate::profile::custom_profile(&server.name, Vec::new()).hint);
    ServerInfo {
        id: server.id.clone(),
        name: server.name.clone(),
        profile_id: server.profile_id.clone(),
        hint,
        ports: server.ports.clone(),
        status,
    }
}

/// Prüft regelmäßig, welche Spielserver laufen, und frischt die Wege auf.
async fn probe_loop(inner: Arc<Inner>) {
    'refresh: loop {
        let (target, servers) = {
            let mut access = lock(&inner.access);
            let target = resolve_target(access.config.target_ip);
            if target != access.target {
                access.disconnect_all(CLOSE_SWITCHED);
                access.target = target;
                inner.servers_changed(&access, None);
            }
            (target, access.config.servers.clone())
        };
        let mut statuses = HashMap::new();
        for server in &servers {
            // Bei Änderungen keine weiteren Ports am vorherigen Ziel prüfen.
            let status = tokio::select! {
                biased;
                _ = inner.shutdown.cancelled() => return,
                _ = inner.probe_changed.notified() => continue 'refresh,
                status = probe_server(target, server) => status,
            };
            statuses.insert(server.id.clone(), status);
        }
        {
            let mut access = lock(&inner.access);
            for session in access.sessions.values_mut() {
                session.path = current_path(&session.conn);
            }
            if access.target == target && access.config.servers == servers {
                inner.servers_changed(&access, Some(&statuses));
            }
        }
        tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            _ = inner.probe_changed.notified() => {}
            _ = tokio::time::sleep(PROBE_EVERY) => {}
        }
    }
}

/// Satisfactory wird über seine eigene Statusabfrage geprüft, weil der Server
/// jeden bloßen Verbindungsaufbau zu TCP 7777 als Warnung ins Log schreibt.
/// Alle anderen Server gelten als online, wenn einer ihrer TCP-Ports antwortet.
/// Reine UDP-Server lassen sich so nicht prüfen.
async fn probe_server(target: Option<IpAddr>, server: &ServerConfig) -> ServerStatus {
    let Some(ip) = target else {
        return ServerStatus::Offline;
    };
    if let Some(port) = query_port(&server.profile_id, &server.ports) {
        return if satisfactory_responds(SocketAddr::new(ip, port), PROBE_TIMEOUT).await {
            ServerStatus::Online
        } else {
            ServerStatus::Offline
        };
    }
    let tcp: Vec<u16> = server
        .ports
        .iter()
        .filter(|p| p.protocol == Protocol::Tcp)
        .map(|p| p.port)
        .collect();
    if tcp.is_empty() {
        return ServerStatus::Unknown;
    }
    for port in tcp {
        if tcp_port_open(SocketAddr::new(ip, port), PROBE_TIMEOUT).await {
            return ServerStatus::Online;
        }
    }
    ServerStatus::Offline
}

async fn accept_loop(inner: Arc<Inner>) {
    let slots = Arc::new(Semaphore::new(MAX_LOGINS));
    loop {
        let incoming = tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            incoming = inner.endpoint.accept() => match incoming {
                Some(incoming) => incoming,
                None => return,
            },
        };
        let Ok(slot) = slots.clone().try_acquire_owned() else {
            incoming.refuse();
            continue;
        };
        let inner = inner.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = inner.shutdown.cancelled() => {}
                result = tokio::time::timeout(LOGIN_TIMEOUT, incoming.into_future()) => match result {
                    Ok(Ok(conn)) => handle_connection(inner.clone(), conn, slot).await,
                    Ok(Err(e)) => debug!("Verbindungsaufbau gescheitert: {e}"),
                    Err(_) => debug!("Verbindungsaufbau abgelaufen"),
                },
            }
        });
    }
}

/// Der Nachweis bezieht sich nur auf den beim Start gelesenen Stand.
struct Login {
    chat_supported: bool,
    presence_supported: bool,
    name: String,
    app_version: Option<String>,
    web_supported: bool,
    confirm: Option<Vec<u8>>,
    revision: u64,
}

impl Inner {
    /// Letzte Entscheidung vor dem Willkommen. Auch während der Anmeldung
    /// entfernte Freunde können hier keine alte Freigabe zurückschreiben.
    fn register(
        &self,
        conn: &Connection,
        login: Login,
        grants: watch::Sender<Vec<WebGrant>>,
    ) -> Result<(HostMessage, Option<IpAddr>, CancellationToken), DenyReason> {
        let id = conn.remote_id();
        let mut access = lock(&self.access);
        if self.shutdown.is_cancelled() {
            return Err(DenyReason::NotHosting);
        }
        let target = access.check_login(&login, &id)?;
        let mut list = access.allowlist.clone();
        list.insert(id, &login.name);
        if list != access.allowlist {
            save_toml(&self.dir.allowlist(), &list).map_err(|e| {
                warn!("Allowlist nicht gespeichert: {e}");
                DenyReason::NotHosting
            })?;
            access.allowlist = list;
        }
        let removed = self.shutdown.child_token();
        let session = Session {
            name: login.name,
            app_version: login.app_version,
            conn: conn.clone(),
            web_supported: login.web_supported,
            grants,
            removed: removed.clone(),
            path: current_path(conn),
        };
        if let Some(old) = access.sessions.insert(id, session) {
            old.close(CLOSE_REPLACED, b"replaced");
        }
        self.refresh_status(&access);
        let welcome = HostMessage::Welcome {
            host_name: access.config.name.clone(),
            app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            servers: match target {
                Some(_) => self.servers.borrow().clone(),
                None => Vec::new(),
            },
            confirm: login.confirm,
            chat_supported: login.chat_supported && self.chat.enabled,
            presence_only: target.is_none(),
        };
        Ok((welcome, target, removed))
    }
}

async fn handle_connection(inner: Arc<Inner>, conn: Connection, slot: OwnedSemaphorePermit) {
    let friend_id = conn.remote_id();
    let login = tokio::time::timeout(LOGIN_TIMEOUT, async {
        let (mut send, mut recv) = accept_control(&conn).await?;
        let result = authenticate(&inner, friend_id, &mut send, &mut recv).await;
        Some((send, recv, result))
    })
    .await;
    let Ok(Some((mut send, recv, result))) = login else {
        debug!("[{}] Anmeldung abgebrochen", friend_id.fmt_short());
        conn.close(CLOSE_DENIED, b"login timeout");
        return;
    };
    // Vor der Momentaufnahme abonnieren, damit uns kein Wechsel entgeht.
    let servers = inner.servers.subscribe();
    let (grants, web) = watch::channel(Vec::new());
    let (welcome, target, removed) =
        match result.and_then(|login| inner.register(&conn, login, grants)) {
            Ok(session) => session,
            Err(reason) => {
                info!(
                    "[{}] abgewiesen: {}",
                    friend_id.fmt_short(),
                    reason.message()
                );
                let _ = tokio::time::timeout(
                    Duration::from_secs(2),
                    write_message(&mut send, &HostMessage::Denied { reason }),
                )
                .await;
                let _ = send.finish();
                // Der Freund schließt, sobald er die Abweisung gelesen hat.
                let _ = tokio::time::timeout(Duration::from_secs(3), conn.closed()).await;
                conn.close(CLOSE_DENIED, b"denied");
                return;
            }
        };

    let welcomed = tokio::select! {
        biased;
        _ = removed.cancelled() => false,
        result = tokio::time::timeout(LOGIN_TIMEOUT, write_message(&mut send, &welcome)) => matches!(result, Ok(Ok(()))),
    };
    if welcomed {
        let chat_supported = matches!(
            welcome,
            HostMessage::Welcome {
                chat_supported: true,
                ..
            }
        );
        drop(slot);
        info!("[{}] verbunden", friend_id.fmt_short());
        // Ohne Hosten gibt es keine Weiterleitung und keine Serverliste.
        let servers = target.map(|_| servers);
        let forwarding = {
            let (conn, web, removed) = (conn.clone(), web.clone(), removed.clone());
            let ports = inner.allowed_ports.clone();
            async move {
                match target {
                    Some(target) => {
                        let forwarder = HostForwarder::new(target, ports).with_web(web);
                        forwarder.serve_until(conn, removed).await
                    }
                    None => conn.closed().await,
                }
            }
        };
        let paths = watch_path_switches(conn.clone(), |_| {
            let mut access = lock(&inner.access);
            if let Some(s) = access.sessions.get_mut(&friend_id) {
                s.path = current_path(&s.conn);
            }
            inner.refresh_status(&access);
        });
        tokio::select! {
            biased;
            _ = removed.cancelled() => {}
            _ = forwarding => {}
            _ = control_loop(servers, web, send, recv) => {}
            _ = inner.chat.run(&conn, true, chat_supported, &removed) => {}
            _ = paths => {}
        }
    }
    // Bei explizitem Entzug bestimmt Session::close den Schließcode.
    if !removed.is_cancelled() {
        removed.cancel();
        conn.close(CLOSE_REPLACED, b"session ended");
    }
    let mut access = lock(&inner.access);
    if access
        .sessions
        .get(&friend_id)
        .is_some_and(|s| s.conn.stable_id() == conn.stable_id())
    {
        access.sessions.remove(&friend_id);
    }
    info!("[{}] getrennt", friend_id.fmt_short());
    inner.refresh_status(&access);
}

/// Nimmt den Steuerkanal an: erster Stream, Art-Byte 0.
async fn accept_control(conn: &Connection) -> Option<(SendStream, RecvStream)> {
    let (send, mut recv) = conn.accept_bi().await.ok()?;
    let mut kind = [0u8; 1];
    recv.read_exact(&mut kind).await.ok()?;
    (StreamKind::try_from(kind[0]) == Ok(StreamKind::Control)).then_some((send, recv))
}

async fn authenticate(
    inner: &Inner,
    friend_id: EndpointId,
    send: &mut SendStream,
    recv: &mut RecvStream,
) -> Result<Login, DenyReason> {
    let hello: FriendMessage = read_message(recv)
        .await
        .map_err(|_| DenyReason::VersionMismatch)?;
    let FriendMessage::Hello {
        version,
        app_version,
        name,
        auth,
        web_supported,
        chat_supported,
        presence_supported,
    } = hello
    else {
        return Err(DenyReason::VersionMismatch);
    };
    if version != PROTOCOL_VERSION {
        return Err(DenyReason::VersionMismatch);
    }
    let name = clean_name(&name).unwrap_or_else(|| "Freund".to_owned());
    let (revision, key) = {
        let access = lock(&inner.access);
        if !access.admits(&friend_id, presence_supported) {
            return Err(DenyReason::NotHosting);
        }
        if access.allowlist.contains(&friend_id) {
            return Ok(Login {
                name,
                app_version,
                web_supported,
                chat_supported,
                presence_supported,
                confirm: None,
                revision: access.revision,
            });
        }
        (access.revision, access.config.password_key.clone())
    };
    let HelloAuth::Password { spake } = auth else {
        return Err(DenyReason::PasswordRequired);
    };
    let key = key.ok_or(DenyReason::NoPassword)?;
    let attempt = Attempt::reserve(&inner.limiter, friend_id).ok_or(DenyReason::TooManyAttempts)?;
    let fail = || async {
        tokio::time::sleep(FAILURE_DELAY).await;
        DenyReason::WrongPassword
    };
    let Ok((auth, challenge)) = HostAuth::respond(&key, &friend_id, &inner.endpoint.id(), &spake)
    else {
        return Err(fail().await);
    };
    write_message(send, &HostMessage::Challenge { spake: challenge })
        .await
        .map_err(|_| DenyReason::WrongPassword)?;
    let Ok(FriendMessage::Confirm { mac }) = read_message(recv).await else {
        return Err(fail().await);
    };
    match auth.verify_friend(&mac) {
        Ok(confirm) => {
            attempt.succeed();
            Ok(Login {
                name,
                app_version,
                web_supported,
                chat_supported,
                presence_supported,
                confirm: Some(confirm),
                revision,
            })
        }
        Err(_) => Err(fail().await),
    }
}

/// Wartet auf eine neue Serverliste. Ohne Hosten kommt nie eine.
async fn next_servers(
    servers: &mut Option<watch::Receiver<Vec<ServerInfo>>>,
) -> Option<Vec<ServerInfo>> {
    let Some(servers) = servers else {
        return std::future::pending().await;
    };
    servers.changed().await.ok()?;
    Some(servers.borrow_and_update().clone())
}

/// Hält den Steuerkanal nach dem Willkommen. Der Entzug hat im äußeren
/// select Vorrang vor allen Lese- und Schreibvorgängen.
async fn control_loop(
    mut servers: Option<watch::Receiver<Vec<ServerInfo>>>,
    mut web: watch::Receiver<Vec<WebGrant>>,
    mut send: SendStream,
    recv: RecvStream,
) {
    let (msg_tx, mut msg_rx) = mpsc::channel::<FriendMessage>(8);
    let reader = read_messages(recv, msg_tx);
    tokio::pin!(reader);
    loop {
        tokio::select! {
            changed = web.changed() => {
                if changed.is_err() { break; }
                let invites = web.borrow_and_update().iter().map(|g| g.invite.clone()).collect();
                if write_message(&mut send, &HostMessage::WebInvites { invites }).await.is_err() {
                    break;
                }
            }
            list = next_servers(&mut servers) => {
                let Some(list) = list else { break };
                if write_message(&mut send, &HostMessage::Servers { servers: list }).await.is_err() {
                    break;
                }
            }
            msg = msg_rx.recv() => match msg {
                Some(FriendMessage::Ping) => {
                    if write_message(&mut send, &HostMessage::Pong).await.is_err() { break; }
                }
                Some(_) => debug!("unerwartete Nachricht im Steuerkanal"),
                None => break,
            },
            _ = &mut reader => break,
        }
    }
}

/// Liest Nachrichten in eigener Aufgabe, damit kein halb gelesenes
/// Paket verloren geht, wenn `select!` einen anderen Zweig nimmt.
pub(crate) async fn read_messages<T: serde::de::DeserializeOwned>(
    mut recv: RecvStream,
    tx: mpsc::Sender<T>,
) {
    while let Ok(msg) = read_message::<T>(&mut recv).await {
        if tx.send(msg).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_check_requires_current_permission_and_target() {
        let id = iroh::SecretKey::generate().public();
        let mut access = Access {
            self_invite: Default::default(),
            config: HostConfig {
                enabled: true,
                ..Default::default()
            },
            allowlist: Allowlist::default(),
            sessions: HashMap::new(),
            web_games: Vec::new(),
            target: None,
            revision: 1,
        };
        let prior = Login {
            chat_supported: false,
            presence_supported: false,
            name: "Alex".into(),
            app_version: None,
            web_supported: false,
            confirm: None,
            revision: 0,
        };
        access.allowlist.insert(id, &prior.name);
        assert_eq!(access.check_login(&prior, &id), Err(DenyReason::NotHosting));
        let target = "192.0.2.1".parse().unwrap();
        access.target = Some(target);
        assert_eq!(access.check_login(&prior, &id), Ok(Some(target)));
        access.allowlist.remove(&id);
        assert_eq!(
            access.check_login(&prior, &id),
            Err(DenyReason::PasswordRequired)
        );
        let stale = Login {
            confirm: Some(vec![]),
            ..prior
        };
        assert_eq!(
            access.check_login(&stale, &id),
            Err(DenyReason::PasswordRequired)
        );
    }

    #[test]
    fn unsafe_addresses_are_never_resolved_to_a_fallback() {
        for ip in [
            "0.0.0.0",
            "127.1.1.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "ff02::1",
        ] {
            assert_eq!(resolve_target(Some(ip.parse().unwrap())), None);
        }
    }

    #[test]
    fn port_limits_apply_to_all_servers_combined() {
        let mut server = ServerConfig {
            id: "s1".into(),
            name: "Spiel".into(),
            profile_id: CUSTOM_PROFILE_ID.into(),
            ports: (1..=MAX_PORTS as u16).map(PortSpec::tcp).collect(),
        };
        assert!(validate_servers(std::slice::from_ref(&server)).is_ok());
        let mut second = server.clone();
        second.ports = vec![PortSpec::udp(42)];
        assert!(matches!(
            validate_servers(&[server.clone(), second]),
            Err(HostError::InvalidPorts)
        ));
        server.ports = vec![PortSpec::udp(0)];
        assert!(matches!(
            validate_servers(&[server]),
            Err(HostError::InvalidPorts)
        ));
    }

    #[test]
    fn clean_name_trims_and_limits() {
        assert_eq!(clean_name("  Max  "), Some("Max".to_owned()));
        assert_eq!(clean_name("\u{7}"), None);
        assert_eq!(clean_name(&"x".repeat(100)).unwrap().len(), MAX_NAME_LEN);
    }

    #[test]
    fn server_ids_fill_gaps() {
        let s = |id: &str| ServerConfig {
            id: id.into(),
            name: String::new(),
            profile_id: String::new(),
            ports: vec![],
        };
        assert_eq!(next_server_id(&[]), "s1");
        assert_eq!(next_server_id(&[s("s1"), s("s3")]), "s2");
    }

    #[tokio::test]
    async fn satisfactory_probe_does_not_touch_tcp() {
        let query = crate::query::spawn_fake_satisfactory().await;
        let api = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = ServerConfig {
            id: "s1".into(),
            name: "Satisfactory".into(),
            profile_id: "satisfactory".into(),
            ports: vec![
                PortSpec::udp(query.port()),
                PortSpec::tcp(api.local_addr().unwrap().port()),
            ],
        };
        let status = probe_server(Some(query.ip()), &server).await;
        assert_eq!(status, ServerStatus::Online);
        let touched = tokio::time::timeout(Duration::from_millis(100), api.accept()).await;
        assert!(touched.is_err(), "TCP-Port wurde angetippt");
    }

    #[test]
    fn udp_only_servers_are_unknown() {
        assert_eq!(
            initial_status(&[PortSpec::udp(2456)]),
            ServerStatus::Unknown
        );
        assert_eq!(
            initial_status(&[PortSpec::tcp(25565)]),
            ServerStatus::Offline
        );
    }
}
