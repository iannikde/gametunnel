//! Die ganze App ohne Oberfläche: ein Endpoint, Host- und Freundes-Dienst,
//! `relays.toml` zur Laufzeit. Oberfläche und Kommandozeile starten diese.

use std::fs::{File, TryLockError};

use iroh::{Endpoint, EndpointId};
use thiserror::Error;

use crate::chat::Chat;
use crate::config::{ConfigDir, ConfigError, create_config_dir};
use crate::endpoint::{EndpointOptions, bind_with_dns, load_or_create_secret_key};
use crate::friend::{FriendError, FriendService};
use crate::host::{HostError, HostService};
use crate::relays::{RelayControl, RelayDns, RelayError, RelaySettings, RelaysError};

#[derive(Debug, Error)]
pub enum StartError {
    #[error("GameTunnel läuft schon (App oder Kommandozeile). Erst dort beenden.")]
    AlreadyRunning,
    #[error("Sperrdatei nicht anlegbar: {0}")]
    Lock(std::io::Error),
    #[error("Schlüssel nicht lesbar: {0}")]
    Key(std::io::Error),
    #[error(transparent)]
    Relays(#[from] RelaysError),
    #[error("Netzwerk nicht startbar: {0}")]
    Bind(String),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Host(#[from] HostError),
    #[error(transparent)]
    Friend(#[from] FriendError),
}

/// Laufende App: Endpoint und beide Dienste.
pub struct GameTunnel {
    pub endpoint: Endpoint,
    pub host: HostService,
    pub chat: Chat,
    pub friend: FriendService,
    pub dir: ConfigDir,
    relays: RelayControl,
    /// Hält die Sperre, solange die App läuft.
    _lock: Option<File>,
}

impl GameTunnel {
    /// Startet alles aus dem Konfigurationsordner.
    pub async fn start(dir: ConfigDir) -> Result<Self, StartError> {
        Self::start_with(dir, false).await
    }

    /// Die Desktop-App bietet Chat, unter Windows auch Browser-Spiele.
    pub async fn start_desktop(dir: ConfigDir) -> Result<Self, StartError> {
        Self::start_configured(dir, false, true).await
    }

    /// Wie [`Self::start`], mit `relay_only` nur über Relays (zum Messen).
    pub async fn start_with(dir: ConfigDir, relay_only: bool) -> Result<Self, StartError> {
        Self::start_configured(dir, relay_only, false).await
    }

    async fn start_configured(
        dir: ConfigDir,
        relay_only: bool,
        desktop: bool,
    ) -> Result<Self, StartError> {
        let lock = lock_instance(&dir)?;
        let secret_key = load_or_create_secret_key(&dir.key()).map_err(StartError::Key)?;
        let relay_settings = RelaySettings::load_or_create(&dir.relays())?;
        let dns = RelayDns::default();
        let endpoint = bind_with_dns(
            EndpointOptions {
                secret_key,
                relay_mode: relay_settings.relay_mode()?,
                accept: true,
                relay_only,
            },
            Some(dns.resolver()),
        )
        .await
        .map_err(|e| StartError::Bind(e.to_string()))?;
        let chat = Chat::new(dir.clone(), desktop);
        let mut app = Self::configured(
            endpoint,
            dir,
            relay_settings,
            desktop && cfg!(windows),
            chat,
            Some(dns),
        )?;
        app._lock = Some(lock);
        Ok(app)
    }

    /// Startet die Dienste auf einem fertigen Endpoint (auch für Tests).
    pub fn with_endpoint(
        endpoint: Endpoint,
        dir: ConfigDir,
        relay_settings: RelaySettings,
    ) -> Result<Self, StartError> {
        Self::with_endpoint_and_web_support(endpoint, dir, relay_settings, false)
    }

    /// Nur Clients mit lokaler HTTPS-Unterstützung dürfen Einladungen anbieten.
    pub fn with_endpoint_and_web_support(
        endpoint: Endpoint,
        dir: ConfigDir,
        relay_settings: RelaySettings,
        web_supported: bool,
    ) -> Result<Self, StartError> {
        let chat = Chat::new(dir.clone(), false);
        Self::configured(endpoint, dir, relay_settings, web_supported, chat, None)
    }

    /// Desktop-Funktionen mit einem lokalen Test-Endpoint ohne Internet prüfen.
    pub fn with_desktop_endpoint(
        endpoint: Endpoint,
        dir: ConfigDir,
        relay_settings: RelaySettings,
        web_supported: bool,
    ) -> Result<Self, StartError> {
        let chat = Chat::for_test_endpoint(dir.clone());
        Self::configured(endpoint, dir, relay_settings, web_supported, chat, None)
    }

    fn configured(
        endpoint: Endpoint,
        dir: ConfigDir,
        relay_settings: RelaySettings,
        web_supported: bool,
        chat: Chat,
        dns: Option<RelayDns>,
    ) -> Result<Self, StartError> {
        // Erst alle fehleranfälligen Lesevorgänge abschließen. Nach dem Start
        // der Host-Aufgaben darf kein Fehler einen unsichtbaren Host hinterlassen.
        let friend_config = dir.load_friend().map_err(FriendError::from)?;
        let relay_urls = relay_settings.urls()?;
        let host = HostService::start_with_chat(endpoint.clone(), dir.clone(), chat.clone())?;
        let friend = FriendService::from_config(
            endpoint.clone(),
            dir.clone(),
            friend_config,
            web_supported,
            chat.clone(),
        );
        let relays = RelayControl::start(endpoint.clone(), dir.clone(), relay_urls, dns);
        Ok(Self {
            endpoint,
            host,
            chat,
            friend,
            dir,
            relays,
            _lock: None,
        })
    }

    pub fn id(&self) -> EndpointId {
        self.endpoint.id()
    }

    /// Die eigene Auswahl und ihre tatsächliche Verbindung auf diesem Rechner.
    pub fn relay_status(&self) -> (Option<String>, bool) {
        self.relays.status(&self.endpoint)
    }

    pub async fn connect_relay(&self, url: &str) -> Result<(), RelayError> {
        self.relays.connect(url).await
    }

    pub async fn disconnect_relay(&self) -> Result<(), RelayError> {
        self.relays.disconnect().await
    }

    /// Trennt alle Verbindungen und schließt den Endpoint.
    pub async fn shutdown(&self) {
        self.relays.stop();
        self.host.shutdown();
        self.friend.shutdown();
        self.endpoint.close().await;
    }
}

/// Zwei Programme mit demselben Schlüssel würden sich gegenseitig die
/// Verbindungen wegnehmen. Die Sperre fällt mit dem Prozess, auch nach Absturz.
fn lock_instance(dir: &ConfigDir) -> Result<File, StartError> {
    create_config_dir(dir.path()).map_err(StartError::Lock)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.path().join("instance.lock"))
        .map_err(StartError::Lock)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(StartError::AlreadyRunning),
        Err(TryLockError::Error(e)) => Err(StartError::Lock(e)),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn invalid_friend_config_starts_no_host() {
        use iroh::{RelayMode, endpoint::presets};
        let temp = tempfile::tempdir().unwrap();
        let dir = ConfigDir::new(temp.path());
        std::fs::write(dir.friend(), "name = =").unwrap();
        std::fs::write(dir.host(), "enabled = true").unwrap();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap();
        let closed = endpoint.closed();
        let result = GameTunnel::with_endpoint(endpoint, dir, RelaySettings::default());
        assert!(matches!(result, Err(StartError::Friend(_))));
        tokio::time::timeout(Duration::from_secs(3), closed)
            .await
            .expect("keine Host-Aufgabe darf den Endpoint festhalten");
    }

    #[test]
    fn second_instance_is_refused() {
        let dir = std::env::temp_dir().join(format!("gt-lock-{}", std::process::id()));
        let dir = ConfigDir::new(dir);
        let first = lock_instance(&dir).unwrap();
        assert!(matches!(
            lock_instance(&dir),
            Err(StartError::AlreadyRunning)
        ));
        drop(first);
        assert!(lock_instance(&dir).is_ok());
        std::fs::remove_dir_all(dir.path()).unwrap();
    }
}
