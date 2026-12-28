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

use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId};
use serde::Serialize;
use thiserror::Error;
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::ALPN;
use crate::auth::{AuthError, FriendAuth, PasswordKey, derive_password_key};
use crate::chat::Chat;
use crate::config::{ConfigDir, ConfigError, FriendConfig, KnownHost, save_toml};
use crate::control::{
    DenyReason, FriendMessage, HelloAuth, HostMessage, PROTOCOL_VERSION, ServerInfo, ServerStatus,
    read_message, write_message,
};
use crate::forward::friend::FriendTunnel;
use crate::host::{
    CLOSE_REMOVED, CLOSE_SWITCHED, MAX_PORTS, MAX_SERVERS, clean_name, read_messages,
};
use crate::net::{choose_loopback, friend_loopback};
use crate::paths::{PathSnapshot, current_path};
use crate::profile::{PortSpec, Protocol};
use crate::web::{WebAccess, WebError, WebInvite, valid_invites};
use crate::wire::StreamKind;

const MAX_LISTENERS: usize = 512;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(30);
const PING_EVERY: Duration = Duration::from_secs(15);
const REFRESH_EVERY: Duration = Duration::from_secs(5);
const RETRY_MIN: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(30);
/// Nach dem Umschalten des Hostens. Der Host ist da und wartet schon.
const RETRY_SWITCHED: Duration = Duration::from_millis(200);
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
    #[error("Für diesen Host läuft bereits eine Anmeldung")]
    LoginPending,
    #[error("Alle lokalen Host-Adressen sind belegt")]
    TooManyHosts,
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
    pub app_version: Option<String>,
    pub servers: Vec<ServerView>,
    pub web_invites: Vec<WebInvite>,
}

/// Verbindungszustand zu einem Host.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SessionState {
    Connecting,
    /// Verbunden, der Host hostet gerade.
    Online,
    /// Verbunden, aber der Host hostet gerade nicht. Nichts ist freigegeben.
    Present,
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
    chat: Chat,
    endpoint: Endpoint,
    dir: ConfigDir,
    web_supported: bool,
    // Änderungen an Datei und laufenden Sitzungen gehören zusammen.
    edits: Mutex<()>,
    config: Mutex<FriendConfig>,
    listener_slots: Arc<Semaphore>,
    sessions: Mutex<HashMap<EndpointId, SessionHandle>>,
    views: Mutex<BTreeMap<EndpointId, HostView>>,
    status: watch::Sender<FriendStatus>,
}

struct SessionHandle {
    cancel: CancellationToken,
    web: Arc<Mutex<Vec<WebAccess>>>,
    password: mpsc::Sender<PasswordKey>,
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
        Ok(Self::from_config(
            endpoint,
            dir.clone(),
            config,
            false,
            Chat::new(dir, false),
        ))
    }

    /// Wie [`Self::start`], aber mit Empfang von Browser-Spiel-Einladungen.
    pub fn start_with_web(endpoint: Endpoint, dir: ConfigDir) -> Result<Self, FriendError> {
        let config = dir.load_friend()?;
        Ok(Self::from_config(
            endpoint,
            dir.clone(),
            config,
            true,
            Chat::new(dir, false),
        ))
    }

    pub(crate) fn from_config(
        endpoint: Endpoint,
        dir: ConfigDir,
        config: FriendConfig,
        web_supported: bool,
        chat: Chat,
    ) -> Self {
        let status = FriendStatus {
            name: config.name.clone(),
            hosts: Vec::new(),
        };
        let hosts = config.hosts.clone();
        let service = Self {
            inner: Arc::new(Inner {
                chat,
                endpoint,
                dir,
                web_supported,
                edits: Mutex::new(()),
                config: Mutex::new(config),
                listener_slots: Arc::new(Semaphore::new(MAX_LISTENERS)),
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

    /// Nur der einladende Host und die noch aktive Sitzung sind zulässig.
    pub fn web_access(&self, host_id: &EndpointId, invite_id: &str) -> Result<WebAccess, WebError> {
        let sessions = lock(&self.inner.sessions);
        let handle = sessions.get(host_id).ok_or(WebError::Expired)?;
        WebAccess::find(&lock(&handle.web), invite_id).ok_or(WebError::Expired)
    }

    pub fn set_name(&self, name: &str) -> Result<(), FriendError> {
        let Some(name) = clean_name(name) else {
            return Ok(());
        };
        let _edit = lock(&self.inner.edits);
        let mut config = lock(&self.inner.config).clone();
        config.name = name;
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
        let _edit = lock(&self.inner.edits);
        if let Some(handle) = lock(&self.inner.sessions).get(&host_id) {
            if let Some(key) = key
                && !lock(&self.inner.views).get(&host_id).is_some_and(|v| {
                    matches!(v.state, SessionState::Online | SessionState::Present)
                })
            {
                handle
                    .password
                    .try_send(key)
                    .map_err(|_| FriendError::LoginPending)?;
            }
            return Ok(());
        }
        let mut config = lock(&self.inner.config).clone();
        if config.hosts.len() >= 253 {
            return Err(FriendError::TooManyHosts);
        }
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
        let _edit = lock(&self.inner.edits);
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
        let _edit = lock(&self.inner.edits);
        lock(&self.inner.sessions).clear();
        lock(&self.inner.views).clear();
        self.inner.publish();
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
            app_version: None,
            servers: Vec::new(),
            web_invites: Vec::new(),
        };
        lock(&self.inner.views).insert(host.id, view);
        self.inner.publish();
        let cancel = CancellationToken::new();
        let web = Arc::default();
        let (password_tx, password_rx) = mpsc::channel(1);
        let session = Session {
            inner: self.inner.clone(),
            host_id: host.id,
            ip,
            cancel: cancel.clone(),
            web: Arc::clone(&web),
        };
        let task = {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = cancel.cancelled() => {}
                    _ = session.run(password, password_rx) => {}
                }
            })
        };
        lock(&self.inner.sessions).insert(
            host.id,
            SessionHandle {
                cancel,
                web,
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
        let _edit = lock(&self.edits);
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
            return;
        }
        *lock(&self.config) = config;
    }
}

/// Eine Verbindung zu einem Host mit allem, was dazugehört.
struct Session {
    inner: Arc<Inner>,
    host_id: EndpointId,
    ip: Ipv4Addr,
    cancel: CancellationToken,
    web: Arc<Mutex<Vec<WebAccess>>>,
}

/// Wie ein Verbindungsversuch endete.
enum Outcome {
    /// Verbindung lief und ist abgerissen: gleich neu verbinden.
    Disconnected,
    /// Der Host hat das Hosten umgeschaltet: sofort neu verbinden.
    Switched,
    /// Host nicht erreichbar: später erneut.
    Unreachable(String),
    Denied(DenyReason),
    InvalidServers,
    Removed,
}

/// Beim Entfernen des Hosts wird die Sitzungsaufgabe abgebrochen. Auch
/// dann schließen wir die Verbindung, selbst wenn andere Aufgaben sie halten.
struct CloseOnDrop<'a>(&'a Connection);

impl Drop for CloseOnDrop<'_> {
    fn drop(&mut self) {
        self.0.close(CLOSE_DONE, b"bye");
    }
}

impl Session {
    async fn run(self, mut key: Option<PasswordKey>, mut password: mpsc::Receiver<PasswordKey>) {
        let (conn_tx, conn_rx) = watch::channel(None);
        let tunnel = FriendTunnel::new(conn_rx);
        let mut listeners =
            Listeners::new(self.ip, tunnel.clone(), self.inner.listener_slots.clone());
        let sweeper = tunnel.sweep_idle();
        tokio::pin!(sweeper);
        let mut retry = RETRY_MIN;
        loop {
            self.set_state(SessionState::Connecting);
            let outcome = tokio::select! {
                _ = &mut sweeper => return,
                outcome = self.connect_once(&mut key, &tunnel, &conn_tx, &mut listeners) => outcome,
            };
            conn_tx.send_replace(None);
            lock(&self.web).clear();
            self.inner.update_view(&self.host_id, |v| {
                v.path = None;
                v.app_version = None;
                v.web_invites.clear();
            });
            if matches!(
                outcome,
                Outcome::Disconnected
                    | Outcome::Switched
                    | Outcome::Removed
                    | Outcome::InvalidServers
            ) {
                // Keine während der Anmeldung doppelt eingegebenen Passwörter wiederverwenden.
                let _ = password.try_recv();
            }
            if matches!(
                outcome,
                Outcome::Removed | Outcome::Denied(_) | Outcome::InvalidServers
            ) {
                listeners.apply(&[]).await;
                self.inner.update_view(&self.host_id, |v| v.servers.clear());
            }
            let wait = match outcome {
                Outcome::Disconnected | Outcome::Switched => {
                    retry = RETRY_MIN;
                    self.set_state(SessionState::Offline {
                        reason: "Verbindung getrennt".into(),
                    });
                    Some(match outcome {
                        Outcome::Switched => RETRY_SWITCHED,
                        _ => RETRY_MIN,
                    })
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
                Outcome::InvalidServers => {
                    self.set_state(SessionState::Blocked {
                        reason: "Der Host hat eine ungültige oder zu große Serverliste gesendet"
                            .into(),
                    });
                    Some(Duration::from_secs(60))
                }
                Outcome::Removed => {
                    self.set_state(SessionState::NeedsPassword {
                        reason: "Der Host hat dich entfernt. Mit Passwort erneut beitreten".into(),
                    });
                    None
                }
            };
            // Ein neues Passwort startet sofort einen neuen Versuch.
            let next = match wait {
                Some(wait) => tokio::select! {
                    _ = tokio::time::sleep(wait) => continue,
                    value = password.recv() => value,
                },
                None => password.recv().await,
            };
            let Some(next) = next else { break };
            key = Some(next);
        }
    }

    fn set_state(&self, state: SessionState) {
        self.inner.update_view(&self.host_id, |v| v.state = state);
    }

    async fn connect_once(
        &self,
        password: &mut Option<PasswordKey>,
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
                debug!("Host {} nicht erreichbar: {e:?}", self.host_id.fmt_short());
                return Outcome::Unreachable("Host nicht erreichbar".into());
            }
            Err(_) => return Outcome::Unreachable("Host antwortet nicht".into()),
        };
        let _close = CloseOnDrop(&conn);
        let name = lock(&self.inner.config).name.clone();
        // Ab dem ersten Login-Versuch ist der Schlüssel verbraucht. Auch bei
        // einem verlorenen Willkommen darf keine automatische Neuanmeldung folgen.
        let key = password.take();
        let login = tokio::time::timeout(
            LOGIN_TIMEOUT,
            login(
                &conn,
                self.inner.endpoint.id(),
                self.host_id,
                &name,
                key.as_ref(),
                self.inner.web_supported,
                self.inner.chat.enabled,
            ),
        )
        .await;
        let Welcome {
            send,
            recv,
            host_name,
            app_version,
            servers,
            chat_supported,
            presence_only,
        } = match login {
            Ok(Ok(welcome)) => welcome,
            Ok(Err(LoginError::Denied(reason))) => {
                if reason == DenyReason::NotHosting {
                    *password = key;
                }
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
        drop(key);
        if !valid_announcement(&servers) {
            conn.close(CLOSE_DONE, b"invalid servers");
            return Outcome::InvalidServers;
        }
        let host_name =
            clean_name(&host_name).unwrap_or_else(|| self.host_id.fmt_short().to_string());
        info!("Bei Host {} angemeldet", self.host_id.fmt_short());
        self.inner.remember_host_name(&self.host_id, &host_name);
        let views = self.server_views(listeners, &servers).await;
        // Eine einzige Änderung, damit niemand „online ohne Namen“ sieht.
        self.inner.update_view(&self.host_id, |v| {
            v.name = host_name;
            v.state = if presence_only {
                SessionState::Present
            } else {
                SessionState::Online
            };
            v.app_version = app_version;
            v.path = current_path(&conn);
            v.servers = views;
        });
        conn_tx.send_replace(Some(conn.clone()));
        tokio::select! {
            outcome = self.online(&conn, send, recv, tunnel, listeners) => outcome,
            _ = self.inner.chat.run(&conn, false, chat_supported, &self.cancel) => Outcome::Disconnected,
        }
    }

    async fn online(
        &self,
        conn: &Connection,
        mut send: SendStream,
        recv: RecvStream,
        tunnel: &FriendTunnel,
        listeners: &mut Listeners,
    ) -> Outcome {
        let web_session = self.cancel.child_token();
        let _guard = web_session.clone().drop_guard();
        let (msg_tx, mut msg_rx) = mpsc::channel::<HostMessage>(8);
        let reader = read_messages(recv, msg_tx);
        tokio::pin!(reader);
        let pump = tunnel.pump(conn);
        tokio::pin!(pump);
        let mut ping = tokio::time::interval(PING_EVERY);
        let mut refresh = tokio::time::interval(REFRESH_EVERY);
        let outcome = loop {
            tokio::select! {
                _ = &mut pump => {
                    debug!("Verbindung zu {} beendet", self.host_id.fmt_short());
                    break Outcome::Disconnected;
                }
                _ = &mut reader => break Outcome::Disconnected,
                msg = msg_rx.recv() => match msg {
                    Some(HostMessage::Servers { servers }) => {
                        if !valid_announcement(&servers) {
                            break Outcome::InvalidServers;
                        }
                        self.apply_servers(listeners, &servers).await;
                    }
                    Some(HostMessage::WebInvites { invites }) => {
                        if !self.inner.web_supported || !valid_invites(&invites) {
                            break Outcome::InvalidServers;
                        }
                        WebAccess::update(&mut lock(&self.web), &invites, conn, &web_session);
                        self.inner.update_view(&self.host_id, |v| v.web_invites = invites);
                    }
                    Some(HostMessage::Removed) => break Outcome::Removed,
                    Some(HostMessage::Pong) => {}
                    Some(_) => debug!("unerwartete Nachricht vom Host"),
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
        match conn.close_reason() {
            Some(ConnectionError::ApplicationClosed(c)) if c.error_code == CLOSE_REMOVED => {
                Outcome::Removed
            }
            Some(ConnectionError::ApplicationClosed(c)) if c.error_code == CLOSE_SWITCHED => {
                Outcome::Switched
            }
            _ => outcome,
        }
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

/// Der offene Steuerkanal und die Angaben des Hosts zu dieser Sitzung.
struct Welcome {
    send: SendStream,
    recv: RecvStream,
    host_name: String,
    app_version: Option<String>,
    servers: Vec<ServerInfo>,
    chat_supported: bool,
    presence_only: bool,
}

/// Meldet sich über den Steuerkanal an.
async fn login(
    conn: &Connection,
    own_id: EndpointId,
    host_id: EndpointId,
    name: &str,
    password: Option<&PasswordKey>,
    web_supported: bool,
    chat_supported: bool,
) -> Result<Welcome, LoginError> {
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
        app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        name: name.to_owned(),
        auth,
        web_supported,
        chat_supported,
        presence_supported: true,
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
                app_version,
                servers,
                confirm,
                chat_supported,
                presence_only,
            } => {
                if let (Some(check), Some(confirm)) = (&check, &confirm) {
                    check
                        .verify(confirm)
                        .map_err(|_| failed(&"Host konnte das Passwort nicht bestätigen"))?;
                } else if check.is_some() {
                    return Err(failed(&"Host hat das Passwort nicht bestätigt"));
                }
                return Ok(Welcome {
                    send,
                    recv,
                    host_name,
                    app_version,
                    // Ohne Hosten zählt keine Serverliste, auch keine mitgeschickte.
                    servers: if presence_only { Vec::new() } else { servers },
                    chat_supported,
                    presence_only,
                });
            }
            HostMessage::Denied { reason } => return Err(LoginError::Denied(reason)),
            _ => debug!("Nachricht vor dem Willkommen ignoriert"),
        }
    }
}

/// Prüfen, bevor wir für fremde Angaben lokale Ressourcen anlegen.
fn valid_announcement(servers: &[ServerInfo]) -> bool {
    servers.len() <= MAX_SERVERS
        && servers.iter().map(|s| s.ports.len()).sum::<usize>() <= MAX_PORTS
        && servers.iter().all(|s| {
            !s.ports.is_empty()
                && s.ports.iter().all(|p| p.port != 0)
                && s.id.len() <= 128
                && s.profile_id.len() <= 128
                && s.name.len() <= 256
                && s.hint.len() <= 2048
        })
}

/// Lokale Listener eines Hosts, je Port einer.
struct Listeners {
    ip: Ipv4Addr,
    tunnel: FriendTunnel,
    slots: Arc<Semaphore>,
    active: HashMap<PortSpec, JoinHandle<()>>,
    conflicts: HashMap<PortSpec, String>,
}

impl Listeners {
    fn new(ip: Ipv4Addr, tunnel: FriendTunnel, slots: Arc<Semaphore>) -> Self {
        Self {
            ip,
            tunnel,
            slots,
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
        // Vor einer erneuten Freigabe müssen Socket und Platz tatsächlich frei sein.
        let stopped: Vec<_> = self
            .active
            .extract_if(|spec, _| !wanted.contains(spec))
            .collect();
        for (_, task) in &stopped {
            task.abort();
        }
        for (_, task) in stopped {
            let _ = task.await;
        }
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
        let slot = self.slots.clone().try_acquire_owned().map_err(|_| {
            std::io::Error::other(
                "Zu viele lokale Ports geöffnet. Bitte einen anderen Host entfernen.",
            )
        })?;
        let bind = (self.ip, spec.port);
        Ok(match spec.protocol {
            Protocol::Tcp => {
                let listener = TcpListener::bind(bind).await?;
                tokio::spawn(async move {
                    let _slot = slot;
                    tunnel.serve_tcp(listener, spec.port).await
                })
            }
            Protocol::Udp => {
                let socket = Arc::new(UdpSocket::bind(bind).await?);
                tokio::spawn(async move {
                    let _slot = slot;
                    tunnel.serve_udp(socket, spec.port).await
                })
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

#[cfg(test)]
mod tests {
    use super::*;

    fn server(ports: Vec<PortSpec>) -> ServerInfo {
        ServerInfo {
            id: "s1".into(),
            name: "Spiel".into(),
            profile_id: "custom".into(),
            hint: String::new(),
            status: ServerStatus::Unknown,
            ports,
        }
    }

    #[test]
    fn invalid_announcements_are_rejected_before_binding() {
        let one = server(vec![PortSpec::udp(1234)]);
        assert!(valid_announcement(&[]));
        assert!(valid_announcement(std::slice::from_ref(&one)));
        assert!(!valid_announcement(&vec![one.clone(); MAX_SERVERS + 1]));
        assert!(!valid_announcement(&[server(vec![])]));
        assert!(!valid_announcement(&[server(vec![PortSpec::tcp(0)])]));
        let full = server((1..=MAX_PORTS as u16).map(PortSpec::tcp).collect());
        assert!(valid_announcement(std::slice::from_ref(&full)));
        assert!(!valid_announcement(&[full, one]));
    }

    #[tokio::test]
    async fn listener_limit_is_shared_and_released_after_removal() {
        let slots = Arc::new(Semaphore::new(1));
        let make = || {
            Listeners::new(
                Ipv4Addr::LOCALHOST,
                FriendTunnel::new(watch::channel(None).1),
                slots.clone(),
            )
        };
        let (mut first, mut second) = (make(), make());
        let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let spec = PortSpec::udp(port);
        let list = [server(vec![spec])];
        first.apply(&list).await;
        assert_eq!(slots.available_permits(), 0);
        second.apply(&list).await;
        assert!(second.conflicts[&spec].contains("Zu viele"));
        first.apply(&[]).await;
        assert_eq!(slots.available_permits(), 1);
        second.apply(&list).await;
        assert!(second.conflicts.is_empty());
        assert_eq!(second.active.len(), 1);
    }
}
