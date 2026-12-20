//! Host-Dienst: nimmt Freunde an, prüft die Anmeldung, schickt die
//! Server-Liste und leitet freigegebene Ports weiter.

pub mod limiter;

use std::collections::{BTreeSet, HashMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId};
use serde::Serialize;
use thiserror::Error;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::auth::{AuthError, HostAuth, derive_password_key};
use crate::config::{
    Allowlist, ConfigDir, ConfigError, HostConfig, ServerConfig, load_toml, save_toml,
};
use crate::control::{
    DenyReason, FriendMessage, HelloAuth, HostMessage, PROTOCOL_VERSION, ServerInfo, ServerStatus,
    read_message, write_message,
};
use crate::forward::host::HostForwarder;
use crate::net::{lan_ip, tcp_port_open};
use crate::paths::{PathSnapshot, current_path, watch_path_switches};
use crate::profile::{CUSTOM_PROFILE_ID, PortSpec, Protocol, find_builtin};
use crate::query::{query_port, satisfactory_responds};
use crate::wire::StreamKind;
use limiter::AttemptLimiter;

const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_EVERY: Duration = Duration::from_secs(5);
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
const FAILURE_DELAY: Duration = Duration::from_secs(1);
const MAX_NAME_LEN: usize = 32;
const MAX_SERVERS: usize = 20;

/// Fehlercode beim Schließen: Freund entfernt.
const CLOSE_REMOVED: VarInt = VarInt::from_u32(10);
/// Fehlercode beim Schließen: abgewiesen.
const CLOSE_DENIED: VarInt = VarInt::from_u32(11);
/// Fehlercode beim Schließen: Hosten beendet oder neue Verbindung desselben Freundes.
const CLOSE_REPLACED: VarInt = VarInt::from_u32(12);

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
    pub friends: Vec<FriendView>,
}

/// Ein Freund aus Sicht des Hosts.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FriendView {
    pub id: String,
    pub name: String,
    pub online: bool,
    pub path: Option<PathSnapshot>,
}

/// Der Host-Dienst. Günstig zu klonen.
#[derive(Clone)]
pub struct HostService {
    inner: Arc<Inner>,
}

struct Inner {
    endpoint: Endpoint,
    dir: ConfigDir,
    config: Mutex<HostConfig>,
    allowlist: Mutex<Allowlist>,
    sessions: Mutex<HashMap<EndpointId, Session>>,
    limiter: Mutex<AttemptLimiter>,
    /// Immer nur eine Passwortprüfung gleichzeitig, mit Pause nach Fehlern.
    auth_lock: tokio::sync::Mutex<()>,
    allowed_ports: watch::Sender<BTreeSet<PortSpec>>,
    servers: watch::Sender<Vec<ServerInfo>>,
    status: watch::Sender<HostStatus>,
    shutdown: CancellationToken,
}

struct Session {
    name: String,
    conn: Connection,
    removed: CancellationToken,
    path: Option<PathSnapshot>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl HostService {
    /// Lädt die Einstellungen und startet Annahme und Statusprüfung.
    ///
    /// Der Endpoint muss das GameTunnel-ALPN annehmen.
    pub fn start(endpoint: Endpoint, dir: ConfigDir) -> Result<Self, HostError> {
        let config = dir.load_host()?;
        let allowlist: Allowlist = load_toml(&dir.allowlist())?;
        let initial = HostStatus {
            host_id: endpoint.id().to_string(),
            enabled: config.enabled,
            name: config.name.clone(),
            has_password: config.password_key.is_some(),
            target_ip: None,
            target_ip_fixed: config.target_ip.is_some(),
            servers: Vec::new(),
            friends: Vec::new(),
        };
        let inner = Arc::new(Inner {
            endpoint,
            dir,
            config: Mutex::new(config),
            allowlist: Mutex::new(allowlist),
            sessions: Mutex::new(HashMap::new()),
            limiter: Mutex::new(AttemptLimiter::default()),
            auth_lock: tokio::sync::Mutex::new(()),
            allowed_ports: watch::channel(BTreeSet::new()).0,
            servers: watch::channel(Vec::new()).0,
            status: watch::channel(initial).0,
            shutdown: CancellationToken::new(),
        });
        inner.servers_changed(None);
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

    /// Hosten an- oder ausschalten. Aus trennt alle Freunde.
    pub fn set_enabled(&self, enabled: bool) -> Result<(), HostError> {
        self.inner.update_config(|c| c.enabled = enabled)?;
        if !enabled {
            for session in lock(&self.inner.sessions).values() {
                session.conn.close(CLOSE_REPLACED, b"not hosting");
            }
        }
        self.inner.servers_changed(None);
        Ok(())
    }

    pub fn set_name(&self, name: &str) -> Result<(), HostError> {
        let name = clean_name(name).ok_or(HostError::EmptyName)?;
        self.inner.update_config(|c| {
            c.name = name;
            c.name_chosen = true;
        })?;
        self.inner.refresh_status();
        Ok(())
    }

    /// Legt das Passwort fest. Freunde in der Allowlist bleiben drin.
    pub fn set_password(&self, password: &str) -> Result<(), HostError> {
        let key = derive_password_key(&self.inner.endpoint.id(), password)?;
        self.inner.update_config(|c| c.password_key = Some(key))?;
        self.inner.refresh_status();
        Ok(())
    }

    /// Feste Adresse des Spielservers, `None` für die LAN-Adresse.
    pub fn set_target_ip(&self, ip: Option<IpAddr>) -> Result<(), HostError> {
        self.inner.update_config(|c| c.target_ip = ip)?;
        self.inner.refresh_status();
        Ok(())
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
        let mut config = lock(&self.inner.config).clone();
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
        self.inner.save_config(config)?;
        self.inner.servers_changed(None);
        Ok(server)
    }

    pub fn remove_server(&self, id: &str) -> Result<(), HostError> {
        let mut config = lock(&self.inner.config).clone();
        let before = config.servers.len();
        config.servers.retain(|s| s.id != id);
        if config.servers.len() == before {
            return Err(HostError::UnknownServer);
        }
        self.inner.save_config(config)?;
        self.inner.servers_changed(None);
        Ok(())
    }

    /// Entfernt einen Freund aus der Allowlist und trennt ihn.
    pub fn remove_friend(&self, id: &EndpointId) -> Result<(), HostError> {
        let mut list = lock(&self.inner.allowlist).clone();
        list.remove(id);
        save_toml(&self.inner.dir.allowlist(), &list)?;
        *lock(&self.inner.allowlist) = list;
        if let Some(session) = lock(&self.inner.sessions).get(id) {
            session.removed.cancel();
        }
        self.inner.refresh_status();
        Ok(())
    }

    /// Beendet Annahme und Statusprüfung und trennt alle Freunde.
    pub fn shutdown(&self) {
        self.inner.shutdown.cancel();
        for session in lock(&self.inner.sessions).values() {
            session.conn.close(CLOSE_REPLACED, b"shutdown");
        }
    }
}

fn clean_name(name: &str) -> Option<String> {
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
    fn update_config(&self, change: impl FnOnce(&mut HostConfig)) -> Result<(), ConfigError> {
        let mut config = lock(&self.config).clone();
        change(&mut config);
        self.save_config(config)
    }

    fn save_config(&self, config: HostConfig) -> Result<(), ConfigError> {
        save_toml(&self.dir.host(), &config)?;
        *lock(&self.config) = config;
        Ok(())
    }

    fn target_ip(&self) -> Option<IpAddr> {
        lock(&self.config).target_ip.or_else(|| lan_ip().ok())
    }

    /// Baut die Server-Liste neu. `statuses` überschreibt den Status je Server-ID.
    fn servers_changed(&self, statuses: Option<&HashMap<String, ServerStatus>>) {
        let config = lock(&self.config).clone();
        let previous = self.servers.borrow().clone();
        let servers: Vec<ServerInfo> = config
            .servers
            .iter()
            .map(|s| {
                let status = statuses
                    .and_then(|m| m.get(&s.id).copied())
                    .or_else(|| previous.iter().find(|p| p.id == s.id).map(|p| p.status))
                    .unwrap_or_else(|| initial_status(&s.ports));
                server_info(s, status)
            })
            .collect();
        let ports: BTreeSet<PortSpec> = if config.enabled {
            config
                .servers
                .iter()
                .flat_map(|s| s.ports.iter().copied())
                .collect()
        } else {
            BTreeSet::new()
        };
        self.allowed_ports.send_if_modified(|current| {
            let changed = *current != ports;
            *current = ports;
            changed
        });
        self.servers.send_if_modified(|current| {
            let changed = *current != servers;
            *current = servers;
            changed
        });
        self.refresh_status();
    }

    fn refresh_status(&self) {
        let config = lock(&self.config).clone();
        let allowlist = lock(&self.allowlist).clone();
        let sessions = lock(&self.sessions);
        let mut friends: Vec<FriendView> = allowlist
            .friends
            .iter()
            .map(|f| {
                let session = sessions.get(&f.id);
                FriendView {
                    id: f.id.to_string(),
                    name: session.map_or_else(|| f.name.clone(), |s| s.name.clone()),
                    online: session.is_some(),
                    path: session.and_then(|s| s.path.clone()),
                }
            })
            .collect();
        friends.sort_by(|a, b| b.online.cmp(&a.online).then_with(|| a.name.cmp(&b.name)));
        drop(sessions);
        let status = HostStatus {
            host_id: self.endpoint.id().to_string(),
            enabled: config.enabled,
            name: config.name.clone(),
            has_password: config.password_key.is_some(),
            target_ip: self.target_ip().map(|ip| ip.to_string()),
            target_ip_fixed: config.target_ip.is_some(),
            servers: self.servers.borrow().clone(),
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
    loop {
        let target = inner.target_ip();
        let servers = lock(&inner.config).servers.clone();
        let mut statuses = HashMap::new();
        for server in &servers {
            statuses.insert(server.id.clone(), probe_server(target, server).await);
        }
        {
            let mut sessions = lock(&inner.sessions);
            for session in sessions.values_mut() {
                session.path = current_path(&session.conn);
            }
        }
        inner.servers_changed(Some(&statuses));
        tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            _ = tokio::time::sleep(PROBE_EVERY) => {}
        }
    }
}

/// Satisfactory wird über seine eigene Statusabfrage geprüft, weil der Server
/// jeden bloßen Verbindungsaufbau zu TCP 7777 als Warnung ins Log schreibt.
/// Alle anderen Server gelten als online, wenn einer ihrer TCP-Ports antwortet.
/// Reine UDP-Server lassen sich so nicht prüfen.
async fn probe_server(target: Option<IpAddr>, server: &ServerConfig) -> ServerStatus {
    let ip = target.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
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
    loop {
        let incoming = tokio::select! {
            _ = inner.shutdown.cancelled() => return,
            incoming = inner.endpoint.accept() => match incoming {
                Some(incoming) => incoming,
                None => return,
            },
        };
        let inner = inner.clone();
        tokio::spawn(async move {
            match incoming.await {
                Ok(conn) => handle_connection(inner, conn).await,
                Err(e) => debug!("Verbindungsaufbau gescheitert: {e}"),
            }
        });
    }
}

/// Ergebnis einer Anmeldung.
struct Login {
    name: String,
    confirm: Option<Vec<u8>>,
}

async fn handle_connection(inner: Arc<Inner>, conn: Connection) {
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
    let login = match result {
        Ok(login) => login,
        Err(reason) => {
            info!(
                "[{}] abgewiesen: {}",
                friend_id.fmt_short(),
                reason.message()
            );
            let _ = write_message(&mut send, &HostMessage::Denied { reason }).await;
            let _ = send.finish();
            // Der Freund schließt, sobald er die Abweisung gelesen hat.
            let _ = tokio::time::timeout(Duration::from_secs(3), conn.closed()).await;
            conn.close(CLOSE_DENIED, b"denied");
            return;
        }
    };

    let welcome = HostMessage::Welcome {
        host_name: lock(&inner.config).name.clone(),
        servers: inner.servers.borrow().clone(),
        confirm: login.confirm,
    };
    if write_message(&mut send, &welcome).await.is_err() {
        return;
    }
    info!("[{}] „{}“ verbunden", friend_id.fmt_short(), login.name);

    let removed = CancellationToken::new();
    {
        let mut sessions = lock(&inner.sessions);
        if let Some(old) = sessions.insert(
            friend_id,
            Session {
                name: login.name.clone(),
                conn: conn.clone(),
                removed: removed.clone(),
                path: current_path(&conn),
            },
        ) {
            old.conn.close(CLOSE_REPLACED, b"replaced");
        }
    }
    inner.refresh_status();

    let target = inner.target_ip().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let forwarder = HostForwarder::new(target, inner.allowed_ports.subscribe());
    let paths = {
        let (inner, conn) = (inner.clone(), conn.clone());
        tokio::spawn(async move {
            let inner2 = inner.clone();
            watch_path_switches(conn.clone(), move |_| {
                if let Some(s) = lock(&inner2.sessions).get_mut(&friend_id) {
                    s.path = current_path(&s.conn);
                }
                inner2.refresh_status();
            })
            .await;
            drop(inner);
        })
    };
    tokio::select! {
        reason = forwarder.serve(conn.clone()) => debug!("[{}] Verbindung beendet: {reason}", friend_id.fmt_short()),
        _ = control_loop(&inner, &conn, send, recv, &removed) => {}
    }
    paths.abort();

    {
        let mut sessions = lock(&inner.sessions);
        if sessions
            .get(&friend_id)
            .is_some_and(|s| s.conn.stable_id() == conn.stable_id())
        {
            sessions.remove(&friend_id);
        }
    }
    info!("[{}] „{}“ getrennt", friend_id.fmt_short(), login.name);
    inner.refresh_status();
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
        name,
        auth,
    } = hello
    else {
        return Err(DenyReason::VersionMismatch);
    };
    if version != PROTOCOL_VERSION {
        return Err(DenyReason::VersionMismatch);
    }
    let (enabled, password_key) = {
        let config = lock(&inner.config);
        (config.enabled, config.password_key.clone())
    };
    if !enabled {
        return Err(DenyReason::NotHosting);
    }
    let name = clean_name(&name).unwrap_or_else(|| "Freund".to_owned());

    if lock(&inner.allowlist).contains(&friend_id) {
        remember_friend(inner, friend_id, &name);
        return Ok(Login {
            name,
            confirm: None,
        });
    }
    let HelloAuth::Password { spake } = auth else {
        return Err(DenyReason::PasswordRequired);
    };
    let key = password_key.ok_or(DenyReason::NoPassword)?;
    if lock(&inner.limiter).is_blocked(&friend_id, Instant::now()) {
        return Err(DenyReason::TooManyAttempts);
    }

    // Eine Prüfung nach der anderen. Nach einem Fehler hält die Pause die
    // Sperre, damit Raten über viele Verbindungen langsam bleibt.
    let _guard = inner.auth_lock.lock().await;
    let fail = || async {
        lock(&inner.limiter).record_failure(friend_id, Instant::now());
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
            lock(&inner.limiter).record_success(&friend_id);
            remember_friend(inner, friend_id, &name);
            Ok(Login {
                name,
                confirm: Some(confirm),
            })
        }
        Err(_) => Err(fail().await),
    }
}

fn remember_friend(inner: &Inner, friend_id: EndpointId, name: &str) {
    let mut list = lock(&inner.allowlist).clone();
    list.insert(friend_id, name);
    if let Err(e) = save_toml(&inner.dir.allowlist(), &list) {
        warn!("Allowlist nicht gespeichert: {e}");
    }
    *lock(&inner.allowlist) = list;
}

/// Hält den Steuerkanal nach dem Willkommen: neue Server-Listen, Lebenszeichen,
/// Entfernen. Endet, wenn der Freund den Kanal schließt oder entfernt wird.
async fn control_loop(
    inner: &Inner,
    conn: &Connection,
    mut send: SendStream,
    recv: RecvStream,
    removed: &CancellationToken,
) {
    let mut servers = inner.servers.subscribe();
    servers.mark_unchanged();
    let (msg_tx, mut msg_rx) = mpsc::channel::<FriendMessage>(8);
    let reader = tokio::spawn(read_messages(recv, msg_tx));
    loop {
        tokio::select! {
            changed = servers.changed() => {
                if changed.is_err() { break; }
                let list = servers.borrow_and_update().clone();
                if write_message(&mut send, &HostMessage::Servers { servers: list }).await.is_err() {
                    break;
                }
            }
            msg = msg_rx.recv() => match msg {
                Some(FriendMessage::Ping) => {
                    if write_message(&mut send, &HostMessage::Pong).await.is_err() { break; }
                }
                Some(other) => debug!("unerwartete Nachricht im Steuerkanal: {other:?}"),
                None => break,
            },
            _ = removed.cancelled() => {
                let _ = write_message(&mut send, &HostMessage::Removed).await;
                let _ = send.finish();
                tokio::time::sleep(Duration::from_millis(300)).await;
                conn.close(CLOSE_REMOVED, b"removed");
                break;
            }
            _ = inner.shutdown.cancelled() => break,
        }
    }
    reader.abort();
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
