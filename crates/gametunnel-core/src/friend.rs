//! Freundes-Dienst: verbindet sich mit Hosts, meldet sich an und öffnet
//! deren Server auf 127.0.0.N.
//!
//! Jeder Host bekommt eine eigene Loopback-Adresse und eine eigene Aufgabe,
//! die bei Abbruch selbst neu verbindet. Die lokalen Listener bleiben dabei
//! offen, damit die Adresse im Spiel gültig bleibt.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId};
use serde::Serialize;
use thiserror::Error;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::ALPN;
use crate::auth::{AuthError, FriendAuth, PasswordKey, derive_password_key};
use crate::config::{ConfigDir, ConfigError, FriendConfig, KnownHost, save_toml};
use crate::control::{
    DenyReason, FriendMessage, HelloAuth, HostMessage, PROTOCOL_VERSION, ServerInfo, ServerStatus,
    read_message, write_message,
};
use crate::forward::friend::FriendTunnel;
use crate::host::read_messages;
use crate::net::{choose_loopback, friend_loopback};
use crate::paths::{PathSnapshot, current_path};
use crate::profile::{PortSpec, Protocol};
use crate::wire::StreamKind;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const PING_EVERY: Duration = Duration::from_secs(15);
const REFRESH_EVERY: Duration = Duration::from_secs(5);
const RETRY_MIN: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(30);
const CLOSE_DONE: VarInt = VarInt::from_u32(0);

#[derive(Debug, Error)]
pub enum FriendError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Auth(#[from] AuthError),
    #[error("Das ist die eigene ID")]
    OwnId,
    #[error("Host nicht in der Liste")]
    UnknownHost,
}

/// Zustand des Freundes für die Oberfläche.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FriendStatus {
    pub name: String,
    pub hosts: Vec<HostView>,
}

/// Ein Host aus Sicht des Freundes.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostView {
    pub id: String,
    pub name: String,
    pub state: SessionState,
    /// Lokale Adresse, z. B. 127.0.0.2.
    pub loopback: String,
    /// Das System kennt nur 127.0.0.1 (macOS ohne Alias).
    pub loopback_fallback: bool,
    pub path: Option<PathSnapshot>,
    pub servers: Vec<ServerView>,
}

/// Verbindungszustand zu einem Host.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionState {
    Connecting,
    Online,
    Offline {
        reason: String,
    },
    /// Passwort nötig oder falsch. Wartet auf eine Eingabe.
    NeedsPassword {
        reason: String,
    },
    /// Abgewiesen aus anderem Grund (zu viele Versuche, Version, entfernt).
    Blocked {
        reason: String,
    },
}

/// Ein Server des Hosts mit lokaler Adresse.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ServerView {
    pub id: String,
    pub name: String,
    pub profile_id: String,
    pub hint: String,
    pub status: ServerStatus,
    /// Adresse zum Kopieren, z. B. `127.0.0.2:7777`.
    pub address: String,
    pub ports: Vec<PortSpec>,
    /// Lokale Ports, die belegt sind (z. B. läuft das Spiel als Server hier).
    pub conflicts: Vec<String>,
}

/// Der Freundes-Dienst. Günstig zu klonen.
#[derive(Clone)]
pub struct FriendService {
    inner: Arc<Inner>,
}

struct Inner {
    endpoint: Endpoint,
    dir: ConfigDir,
    config: Mutex<FriendConfig>,
    sessions: Mutex<HashMap<EndpointId, SessionHandle>>,
    views: Mutex<BTreeMap<EndpointId, HostView>>,
    status: watch::Sender<FriendStatus>,
}

struct SessionHandle {
    cancel: CancellationToken,
    password: watch::Sender<Option<PasswordKey>>,
    task: JoinHandle<()>,
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.task.abort();
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl FriendService {
    /// Lädt die bekannten Hosts und verbindet sich mit allen.
    pub fn start(endpoint: Endpoint, dir: ConfigDir) -> Result<Self, FriendError> {
        let config = dir.load_friend()?;
        Ok(Self::from_config(endpoint, dir, config))
    }

    pub(crate) fn from_config(endpoint: Endpoint, dir: ConfigDir, config: FriendConfig) -> Self {
        let status = FriendStatus {
            name: config.name.clone(),
            hosts: Vec::new(),
        };
        let hosts = config.hosts.clone();
        let service = Self {
            inner: Arc::new(Inner {
                endpoint,
                dir,
                config: Mutex::new(config),
                sessions: Mutex::new(HashMap::new()),
                views: Mutex::new(BTreeMap::new()),
                status: watch::channel(status).0,
            }),
        };
        for host in hosts {
            service.spawn_session(&host, None);
        }
        service
    }

    pub fn status(&self) -> watch::Receiver<FriendStatus> {
        self.inner.status.subscribe()
    }

    pub fn snapshot(&self) -> FriendStatus {
        self.inner.status.borrow().clone()
    }

    pub fn set_name(&self, name: &str) -> Result<(), FriendError> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(());
        }
        let mut config = lock(&self.inner.config).clone();
        config.name = name.chars().take(32).collect();
        config.name_chosen = true;
        save_toml(&self.inner.dir.friend(), &config)?;
        *lock(&self.inner.config) = config;
        self.inner.publish();
        Ok(())
    }

    /// Fügt einen Host hinzu oder gibt für einen bekannten Host ein Passwort an.
    pub fn add_host(&self, host_id: EndpointId, password: Option<&str>) -> Result<(), FriendError> {
        if host_id == self.inner.endpoint.id() {
            return Err(FriendError::OwnId);
        }
        let key = match password.map(str::trim).filter(|p| !p.is_empty()) {
            Some(pw) => Some(derive_password_key(&host_id, pw)?),
            None => None,
        };
        if let Some(handle) = lock(&self.inner.sessions).get(&host_id) {
            if key.is_some() {
                handle.password.send_replace(key);
            }
            return Ok(());
        }
        let mut config = lock(&self.inner.config).clone();
        let host = KnownHost {
            id: host_id,
            name: host_id.fmt_short().to_string(),
            loopback: config.next_loopback(),
        };
        config.hosts.push(host.clone());
        save_toml(&self.inner.dir.friend(), &config)?;
        *lock(&self.inner.config) = config;
        self.spawn_session(&host, key);
        Ok(())
    }

    /// Entfernt einen Host und schließt seine lokalen Adressen.
    pub fn remove_host(&self, host_id: &EndpointId) -> Result<(), FriendError> {
        let mut config = lock(&self.inner.config).clone();
        let before = config.hosts.len();
        config.hosts.retain(|h| &h.id != host_id);
        if config.hosts.len() == before {
            return Err(FriendError::UnknownHost);
        }
        save_toml(&self.inner.dir.friend(), &config)?;
        *lock(&self.inner.config) = config;
        lock(&self.inner.sessions).remove(host_id);
        lock(&self.inner.views).remove(host_id);
        self.inner.publish();
        Ok(())
    }

    /// Trennt alle Hosts.
    pub fn shutdown(&self) {
        lock(&self.inner.sessions).clear();
    }

    fn spawn_session(&self, host: &KnownHost, password: Option<PasswordKey>) {
        let (ip, fallback) = choose_loopback(friend_loopback(host.loopback));
        let view = HostView {
            id: host.id.to_string(),
            name: host.name.clone(),
            state: SessionState::Connecting,
            loopback: ip.to_string(),
            loopback_fallback: fallback,
            path: None,
            servers: Vec::new(),
        };
        lock(&self.inner.views).insert(host.id, view);
        self.inner.publish();
        let cancel = CancellationToken::new();
        let (password_tx, password_rx) = watch::channel(password);
        let session = Session {
            inner: self.inner.clone(),
            host_id: host.id,
            ip,
        };
        let task = {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = cancel.cancelled() => {}
                    _ = session.run(password_rx) => {}
                }
            })
        };
        lock(&self.inner.sessions).insert(
            host.id,
            SessionHandle {
                cancel,
                password: password_tx,
                task,
            },
        );
    }
}

impl Inner {
    fn publish(&self) {
        let status = FriendStatus {
            name: lock(&self.config).name.clone(),
            hosts: lock(&self.views).values().cloned().collect(),
        };
        self.status.send_if_modified(|current| {
            let changed = *current != status;
            *current = status;
            changed
        });
    }

    fn update_view(&self, host_id: &EndpointId, change: impl FnOnce(&mut HostView)) {
        if let Some(view) = lock(&self.views).get_mut(host_id) {
            change(view);
        }
        self.publish();
    }

    fn remember_host_name(&self, host_id: &EndpointId, name: &str) {
        let mut config = lock(&self.config).clone();
        let Some(host) = config.hosts.iter_mut().find(|h| &h.id == host_id) else {
            return;
        };
        if host.name == name {
            return;
        }
        host.name = name.to_owned();
        if let Err(e) = save_toml(&self.dir.friend(), &config) {
            warn!("friend.toml nicht gespeichert: {e}");
        }
        *lock(&self.config) = config;
    }
}

/// Eine Verbindung zu einem Host mit allem, was dazugehört.
struct Session {
    inner: Arc<Inner>,
    host_id: EndpointId,
    ip: Ipv4Addr,
}

/// Wie ein Verbindungsversuch endete.
enum Outcome {
    /// Verbindung lief und ist abgerissen: gleich neu verbinden.
    Disconnected,
    /// Host nicht erreichbar: später erneut.
    Unreachable(String),
    Denied(DenyReason),
    Removed,
}

impl Session {
    async fn run(self, mut password: watch::Receiver<Option<PasswordKey>>) {
        let (conn_tx, conn_rx) = watch::channel(None);
        let tunnel = FriendTunnel::new(conn_rx);
        let mut listeners = Listeners::new(self.ip, tunnel.clone());
        let sweeper = {
            let tunnel = tunnel.clone();
            tokio::spawn(async move { tunnel.sweep_idle().await })
        };
        let mut retry = RETRY_MIN;
        loop {
            self.set_state(SessionState::Connecting);
            let key = password.borrow_and_update().clone();
            let outcome = self
                .connect_once(key.as_ref(), &tunnel, &conn_tx, &mut listeners)
                .await;
            conn_tx.send_replace(None);
            self.inner.update_view(&self.host_id, |v| v.path = None);
            let wait = match outcome {
                Outcome::Disconnected => {
                    retry = RETRY_MIN;
                    self.set_state(SessionState::Offline {
                        reason: "Verbindung getrennt".into(),
                    });
                    Some(RETRY_MIN)
                }
                Outcome::Unreachable(reason) => {
                    self.set_state(SessionState::Offline { reason });
                    let wait = retry;
                    retry = (retry * 2).min(RETRY_MAX);
                    Some(wait)
                }
                Outcome::Denied(reason) => match reason {
                    DenyReason::PasswordRequired
                    | DenyReason::WrongPassword
                    | DenyReason::NoPassword => {
                        self.set_state(SessionState::NeedsPassword {
                            reason: reason.message().into(),
                        });
                        None
                    }
                    DenyReason::NotHosting => {
                        self.set_state(SessionState::Offline {
                            reason: reason.message().into(),
                        });
                        Some(RETRY_MAX)
                    }
                    DenyReason::TooManyAttempts | DenyReason::VersionMismatch => {
                        self.set_state(SessionState::Blocked {
                            reason: reason.message().into(),
                        });
                        Some(Duration::from_secs(60))
                    }
                },
                Outcome::Removed => {
                    self.set_state(SessionState::NeedsPassword {
                        reason: "Der Host hat dich entfernt. Mit Passwort erneut beitreten".into(),
                    });
                    None
                }
            };
            // Ein neues Passwort startet sofort einen neuen Versuch.
            match wait {
                Some(wait) => {
                    tokio::select! {
                        _ = tokio::time::sleep(wait) => {}
                        _ = password.changed() => {}
                    }
                }
                None => {
                    if password.changed().await.is_err() {
                        break;
                    }
                }
            }
        }
        sweeper.abort();
    }

    fn set_state(&self, state: SessionState) {
        self.inner.update_view(&self.host_id, |v| v.state = state);
    }

    async fn connect_once(
        &self,
        password: Option<&PasswordKey>,
        tunnel: &FriendTunnel,
        conn_tx: &watch::Sender<Option<Connection>>,
        listeners: &mut Listeners,
    ) -> Outcome {
        let conn = match tokio::time::timeout(
            CONNECT_TIMEOUT,
            self.inner.endpoint.connect(self.host_id, ALPN),
        )
        .await
        {
            Ok(Ok(conn)) => conn,
            Ok(Err(e)) => {
                debug!("Host {} nicht erreichbar: {e}", self.host_id.fmt_short());
                return Outcome::Unreachable("Host nicht erreichbar".into());
            }
            Err(_) => return Outcome::Unreachable("Host antwortet nicht".into()),
        };
        let name = lock(&self.inner.config).name.clone();
        let login = tokio::time::timeout(
            LOGIN_TIMEOUT,
            login(
                &conn,
                self.inner.endpoint.id(),
                self.host_id,
                &name,
                password,
            ),
        )
        .await;
        let (send, recv, host_name, servers) = match login {
            Ok(Ok(welcome)) => welcome,
            Ok(Err(LoginError::Denied(reason))) => {
                conn.close(CLOSE_DONE, b"denied");
                return Outcome::Denied(reason);
            }
            Ok(Err(LoginError::Failed(reason))) => {
                conn.close(CLOSE_DONE, b"login failed");
                return Outcome::Unreachable(reason);
            }
            Err(_) => {
                conn.close(CLOSE_DONE, b"login timeout");
                return Outcome::Unreachable("Anmeldung dauert zu lange".into());
            }
        };
        info!("Bei „{host_name}“ angemeldet");
        self.inner.remember_host_name(&self.host_id, &host_name);
        let views = self.server_views(listeners, &servers).await;
        // Eine einzige Änderung, damit niemand „online ohne Namen“ sieht.
        self.inner.update_view(&self.host_id, |v| {
            v.name = host_name.clone();
            v.state = SessionState::Online;
            v.path = current_path(&conn);
            v.servers = views;
        });
        conn_tx.send_replace(Some(conn.clone()));
        self.online(&conn, send, recv, tunnel, listeners).await
    }

    async fn online(
        &self,
        conn: &Connection,
        mut send: SendStream,
        recv: RecvStream,
        tunnel: &FriendTunnel,
        listeners: &mut Listeners,
    ) -> Outcome {
        let (msg_tx, mut msg_rx) = mpsc::channel::<HostMessage>(8);
        let reader = tokio::spawn(read_messages(recv, msg_tx));
        let pump = tunnel.pump(conn);
        tokio::pin!(pump);
        let mut ping = tokio::time::interval(PING_EVERY);
        let mut refresh = tokio::time::interval(REFRESH_EVERY);
        let outcome = loop {
            tokio::select! {
                reason = &mut pump => {
                    debug!("Verbindung zu {} beendet: {reason}", self.host_id.fmt_short());
                    break Outcome::Disconnected;
                }
                msg = msg_rx.recv() => match msg {
                    Some(HostMessage::Servers { servers }) => self.apply_servers(listeners, &servers).await,
                    Some(HostMessage::Removed) => break Outcome::Removed,
                    Some(HostMessage::Pong) => {}
                    Some(other) => debug!("unerwartete Nachricht vom Host: {other:?}"),
                    None => break Outcome::Disconnected,
                },
                _ = ping.tick() => {
                    if write_message(&mut send, &FriendMessage::Ping).await.is_err() {
                        break Outcome::Disconnected;
                    }
                }
                _ = refresh.tick() => {
                    let path = current_path(conn);
                    self.inner.update_view(&self.host_id, |v| v.path = path);
                }
            }
        };
        reader.abort();
        conn.close(CLOSE_DONE, b"bye");
        outcome
    }

    async fn apply_servers(&self, listeners: &mut Listeners, servers: &[ServerInfo]) {
        let views = self.server_views(listeners, servers).await;
        self.inner.update_view(&self.host_id, |v| v.servers = views);
    }

    /// Passt die Listener an und baut daraus die Server-Ansicht.
    async fn server_views(
        &self,
        listeners: &mut Listeners,
        servers: &[ServerInfo],
    ) -> Vec<ServerView> {
        listeners.apply(servers).await;
        servers
            .iter()
            .map(|s| ServerView {
                id: s.id.clone(),
                name: s.name.clone(),
                profile_id: s.profile_id.clone(),
                hint: s.hint.clone(),
                status: s.status,
                address: match s.main_port() {
                    Some(port) => format!("{}:{port}", self.ip),
                    None => self.ip.to_string(),
                },
                ports: s.ports.clone(),
                conflicts: s
                    .ports
                    .iter()
                    .filter_map(|p| listeners.conflicts.get(p).map(|e| format!("{p}: {e}")))
                    .collect(),
            })
            .collect()
    }
}

enum LoginError {
    Denied(DenyReason),
    Failed(String),
}

/// Meldet sich über den Steuerkanal an. Gibt bei Erfolg den offenen Kanal,
/// den Namen des Hosts und die Server-Liste zurück.
async fn login(
    conn: &Connection,
    own_id: EndpointId,
    host_id: EndpointId,
    name: &str,
    password: Option<&PasswordKey>,
) -> Result<(SendStream, RecvStream, String, Vec<ServerInfo>), LoginError> {
    let failed = |e: &dyn std::fmt::Display| LoginError::Failed(format!("Anmeldung gestört: {e}"));
    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| failed(&e))?;
    send.write_all(&[StreamKind::Control as u8])
        .await
        .map_err(|e| failed(&e))?;
    let (mut spake, auth) = match password {
        Some(key) => {
            let (state, msg) = FriendAuth::start(key, &own_id, &host_id);
            (Some(state), HelloAuth::Password { spake: msg })
        }
        None => (None, HelloAuth::Known),
    };
    let hello = FriendMessage::Hello {
        version: PROTOCOL_VERSION,
        name: name.to_owned(),
        auth,
    };
    write_message(&mut send, &hello)
        .await
        .map_err(|e| failed(&e))?;
    let mut check = None;
    loop {
        let msg: HostMessage = read_message(&mut recv).await.map_err(|e| failed(&e))?;
        match msg {
            HostMessage::Challenge { spake: host_msg } => {
                let state = spake
                    .take()
                    .ok_or_else(|| failed(&"unerwartete Rückfrage"))?;
                let (mac, host_check) = state
                    .finish(&host_msg)
                    .map_err(|_| LoginError::Denied(DenyReason::WrongPassword))?;
                write_message(&mut send, &FriendMessage::Confirm { mac })
                    .await
                    .map_err(|e| failed(&e))?;
                check = Some(host_check);
            }
            HostMessage::Welcome {
                host_name,
                servers,
                confirm,
            } => {
                if let (Some(check), Some(confirm)) = (&check, &confirm) {
                    check
                        .verify(confirm)
                        .map_err(|_| failed(&"Host konnte das Passwort nicht bestätigen"))?;
                } else if check.is_some() {
                    return Err(failed(&"Host hat das Passwort nicht bestätigt"));
                }
                return Ok((send, recv, host_name, servers));
            }
            HostMessage::Denied { reason } => return Err(LoginError::Denied(reason)),
            other => debug!("Nachricht vor dem Willkommen ignoriert: {other:?}"),
        }
    }
}

/// Lokale Listener eines Hosts, je Port einer.
struct Listeners {
    ip: Ipv4Addr,
    tunnel: FriendTunnel,
    active: HashMap<PortSpec, JoinHandle<()>>,
    conflicts: HashMap<PortSpec, String>,
}

impl Listeners {
    fn new(ip: Ipv4Addr, tunnel: FriendTunnel) -> Self {
        Self {
            ip,
            tunnel,
            active: HashMap::new(),
            conflicts: HashMap::new(),
        }
    }

    /// Öffnet Listener für alle Ports der Server und schließt überzählige.
    async fn apply(&mut self, servers: &[ServerInfo]) {
        let wanted: BTreeSet<PortSpec> = servers
            .iter()
            .flat_map(|s| s.ports.iter().copied())
            .collect();
        self.active.retain(|spec, task| {
            let keep = wanted.contains(spec);
            if !keep {
                task.abort();
            }
            keep
        });
        self.conflicts.retain(|spec, _| wanted.contains(spec));
        for spec in wanted {
            if self.active.contains_key(&spec) {
                continue;
            }
            match self.open(spec).await {
                Ok(task) => {
                    self.conflicts.remove(&spec);
                    self.active.insert(spec, task);
                }
                Err(e) => {
                    warn!(
                        "{}:{} ({}) nicht nutzbar: {e}",
                        self.ip, spec.port, spec.protocol
                    );
                    self.conflicts.insert(spec, port_error_text(&e));
                }
            }
        }
    }

    async fn open(&self, spec: PortSpec) -> std::io::Result<JoinHandle<()>> {
        let tunnel = self.tunnel.clone();
        let bind = (self.ip, spec.port);
        Ok(match spec.protocol {
            Protocol::Tcp => {
                let listener = TcpListener::bind(bind).await?;
                tokio::spawn(async move { tunnel.serve_tcp(listener, spec.port).await })
            }
            Protocol::Udp => {
                let socket = Arc::new(UdpSocket::bind(bind).await?);
                tokio::spawn(async move { tunnel.serve_udp(socket, spec.port).await })
            }
        })
    }
}

impl Drop for Listeners {
    fn drop(&mut self) {
        for task in self.active.values() {
            task.abort();
        }
    }
}

fn port_error_text(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::AddrInUse => {
            "Port belegt (läuft hier ein Server dieses Spiels?)".into()
        }
        std::io::ErrorKind::PermissionDenied => "keine Berechtigung für diesen Port".into(),
        _ => e.to_string(),
    }
}
