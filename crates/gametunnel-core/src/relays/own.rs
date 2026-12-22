//! Ein einziger Hintergrunddienst verwaltet die vom Nutzer gepflegte
//! Basisliste und die zeitweise Auswahl eines eigenen Heimat-Relays.
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use iroh::endpoint::{PortmapperConfig, presets};
use iroh::{Endpoint, RelayMode, RelayUrl, Watcher};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tracing::{info, warn};

use super::{RelayDns, RelaySettings, address, replace};
use crate::config::{ConfigDir, load_toml, save_toml};

const REFRESH: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub enum RelayError {
    #[error(
        "Gib einen öffentlichen Hostnamen oder eine HTTPS-Adresse ohne Pfad und Zugangsdaten ein."
    )]
    InvalidAddress,
    #[error("Das Relay antwortet nicht. Prüfe Adresse, Zertifikat und Internetverbindung.")]
    Unreachable,
    #[error(
        "Das Relay hat den Zugriff verweigert. Lass deine GameTunnel-ID beim Betreiber freischalten."
    )]
    Denied,
    #[error("Das Relay unterstützt diese iroh-Version nicht.")]
    Incompatible,
    #[error("Die Relay-Auswahl konnte nicht gespeichert werden.")]
    Save,
    #[error("Eigene Relays sind in dieser Konfiguration deaktiviert.")]
    Disabled,
    #[error("Die Relay-Auswahl ist gerade nicht verfügbar. Versuche es gleich noch einmal.")]
    Busy,
}

#[derive(Serialize, Deserialize, Default)]
struct Preference {
    url: Option<String>,
}

struct Change {
    url: Option<RelayUrl>,
    reply: oneshot::Sender<Result<(), RelayError>>,
}

pub(crate) struct RelayControl {
    selection: watch::Receiver<Option<RelayUrl>>,
    changes: mpsc::Sender<Change>,
    task: JoinHandle<()>,
}

impl RelayControl {
    pub(crate) fn start(
        endpoint: Endpoint,
        dir: ConfigDir,
        base: BTreeSet<RelayUrl>,
        dns: Option<RelayDns>,
    ) -> Self {
        let path = dir.path().join("own-relay.toml");
        // Fremde Test-Endpoints haben keinen DNS-Schutz für eigene Relays.
        let saved = dns
            .as_ref()
            .and_then(|_| load_toml::<Preference>(&path).ok())
            .and_then(|prefs| prefs.url)
            .and_then(|text| address::parse(&text).ok());
        let (selected, selection) = watch::channel(saved.clone());
        let (changes, requests) = mpsc::channel(1);
        let worker = Worker {
            endpoint,
            dns,
            path,
            selected,
            base,
            active: None,
        };
        let task = tokio::spawn(worker.run(dir.relays(), requests, saved));
        Self {
            selection,
            changes,
            task,
        }
    }

    pub(crate) fn status(&self, endpoint: &Endpoint) -> (Option<String>, bool) {
        let Some(url) = self.selection.borrow().clone() else {
            return (None, false);
        };
        (Some(url.to_string()), connected(endpoint, &url))
    }

    pub(crate) async fn connect(&self, text: &str) -> Result<(), RelayError> {
        self.change(Some(address::parse(text)?)).await
    }

    pub(crate) async fn disconnect(&self) -> Result<(), RelayError> {
        self.change(None).await
    }

    async fn change(&self, url: Option<RelayUrl>) -> Result<(), RelayError> {
        let (reply, result) = oneshot::channel();
        self.changes
            .try_send(Change { url, reply })
            .map_err(|_| RelayError::Busy)?;
        result.await.map_err(|_| RelayError::Busy)?
    }

    pub(crate) fn stop(&self) {
        self.task.abort();
    }
}

struct Worker {
    endpoint: Endpoint,
    dns: Option<RelayDns>,
    path: PathBuf,
    selected: watch::Sender<Option<RelayUrl>>,
    base: BTreeSet<RelayUrl>,
    active: Option<RelayUrl>,
}

impl Worker {
    async fn run(
        mut self,
        manual: PathBuf,
        mut requests: mpsc::Receiver<Change>,
        saved: Option<RelayUrl>,
    ) {
        let modified = || std::fs::metadata(&manual).and_then(|m| m.modified()).ok();
        let mut last = modified();
        if let Some(url) = saved
            && let Err(error) = self.connect(url, false).await
        {
            warn!("Eigene Relay-Auswahl inaktiv: {error}");
        }
        let mut poll = tokio::time::interval(REFRESH);
        loop {
            tokio::select! {
                request = requests.recv() => {
                    let Some(Change{url, reply}) = request else { break };
                    let result = match url {
                        Some(url) => self.connect(url, true).await,
                        None => self.disconnect().await,
                    };
                    let _ = reply.send(result);
                }
                _ = poll.tick() => {
                    let now = modified();
                    if now != last {
                        last = now;
                        match std::fs::read_to_string(&manual)
                            .map_err(super::RelaysError::from)
                            .and_then(|s| RelaySettings::parse(&s)?.urls())
                        {
                            Ok(next) => {
                                if self.active.is_none() {
                                    replace(&self.endpoint, &self.base, &next).await;
                                }
                                self.base = next;
                                info!("relays.toml neu geladen");
                            }
                            Err(error) => warn!("relays.toml nicht übernommen: {error}"),
                        }
                    }
                    if self.active.as_ref().is_some_and(|url| !connected(&self.endpoint, url)) {
                        self.restore().await;
                    }
                }
            }
        }
    }

    async fn connect(&mut self, url: RelayUrl, persist: bool) -> Result<(), RelayError> {
        if self.base.is_empty() {
            return Err(RelayError::Disabled);
        }
        let dns = self.dns.as_ref().ok_or(RelayError::Disabled)?;
        dns.check(&url).await?;
        if !connected(&self.endpoint, &url) {
            probe(&self.endpoint, &url, dns).await?;
        }
        self.activate(url, persist).await
    }

    fn current(&self) -> BTreeSet<RelayUrl> {
        match &self.active {
            Some(url) => BTreeSet::from([url.clone()]),
            None => self.base.clone(),
        }
    }

    async fn activate(&mut self, url: RelayUrl, persist: bool) -> Result<(), RelayError> {
        let previous = self.current();
        let next = BTreeSet::from([url.clone()]);
        replace(&self.endpoint, &previous, &next).await;
        // Erst nach dem Handshake auf dem eigentlichen Endpoint speichern.
        let result = wait_connected(&self.endpoint, &url).await.and_then(|()| {
            if persist {
                save_toml(
                    &self.path,
                    &Preference {
                        url: Some(url.to_string()),
                    },
                )
                .map_err(|_| RelayError::Save)?;
            }
            Ok(())
        });
        if let Err(error) = result {
            replace(&self.endpoint, &next, &previous).await;
            return Err(error);
        }
        self.selected.send_replace(Some(url.clone()));
        self.active = Some(url);
        Ok(())
    }

    async fn disconnect(&mut self) -> Result<(), RelayError> {
        save_toml(&self.path, &Preference::default()).map_err(|_| RelayError::Save)?;
        self.restore().await;
        self.selected.send_replace(None);
        Ok(())
    }

    async fn restore(&mut self) {
        replace(&self.endpoint, &self.current(), &self.base).await;
        self.active = None;
    }
}

fn connected(endpoint: &Endpoint, url: &RelayUrl) -> bool {
    !endpoint.is_closed()
        && endpoint
            .home_relay_status()
            .get()
            .iter()
            .any(|relay| relay.url() == url && relay.is_connected())
}

/// Ein abgelehntes neues Relay darf die aktuelle Verbindung nicht unterbrechen.
/// Die Probe hat für Freigabelisten dieselbe ID und veröffentlicht keine Adressen.
fn probe_builder(endpoint: &Endpoint, url: &RelayUrl, dns: &RelayDns) -> iroh::endpoint::Builder {
    Endpoint::builder(presets::Minimal)
        .secret_key(endpoint.secret_key().clone())
        .clear_ip_transports()
        .relay_mode(RelayMode::custom([url.clone()]))
        .dns_resolver(dns.resolver())
        .portmapper_config(PortmapperConfig::Disabled)
}

async fn probe(endpoint: &Endpoint, url: &RelayUrl, dns: &RelayDns) -> Result<(), RelayError> {
    let test = probe_builder(endpoint, url, dns)
        .bind()
        .await
        .map_err(|_| RelayError::Unreachable)?;
    let result = wait_connected(&test, url).await;
    test.close().await;
    result
}

async fn wait_connected(endpoint: &Endpoint, url: &RelayUrl) -> Result<(), RelayError> {
    let mut watch = endpoint.home_relay_status();
    let check = async {
        loop {
            for relay in watch.get().iter().filter(|relay| relay.url() == url) {
                if relay.is_connected() {
                    return Ok(());
                }
                if relay.auth_denied_reason().is_some() {
                    return Err(RelayError::Denied);
                }
                if relay.is_protocol_incompatible() {
                    return Err(RelayError::Incompatible);
                }
                if relay.last_error().is_some() {
                    return Err(RelayError::Unreachable);
                }
            }
            watch.updated().await.map_err(|_| RelayError::Unreachable)?;
        }
    };
    tokio::time::timeout(CONNECT_TIMEOUT, check)
        .await
        .map_err(|_| RelayError::Unreachable)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::{test_utils::run_relay_server_with, tls::CaTlsConfig};

    #[tokio::test]
    async fn relay_probe_uses_the_same_identity_without_publishing() {
        let (_, relay, _server) = run_relay_server_with(false).await.unwrap();
        let ep = Endpoint::builder(presets::Minimal).bind().await.unwrap();
        let test = probe_builder(&ep, &relay, &RelayDns::default())
            .ca_tls_config(CaTlsConfig::insecure_skip_verify())
            .bind()
            .await
            .unwrap();
        assert_eq!(ep.id(), test.id());
        wait_connected(&test, &relay).await.unwrap();
        test.close().await;
        ep.close().await;
    }

    #[tokio::test]
    async fn switch_and_restore_live_home_relay_without_changing_manual_settings() {
        let (map, original, _server) = run_relay_server_with(false).await.unwrap();
        let (_, own, server) = run_relay_server_with(false).await.unwrap();
        // Nur die beiden lokalen Test-Relays verwenden selbstsignierte Zertifikate.
        let ep = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Custom(map))
            .ca_tls_config(CaTlsConfig::insecure_skip_verify())
            .portmapper_config(PortmapperConfig::Disabled)
            .bind()
            .await
            .unwrap();
        wait_connected(&ep, &original).await.unwrap();

        let tmp = tempfile::tempdir().unwrap();
        let dir = ConfigDir::new(tmp.path());
        let manual = format!("use_defaults = false\n[[relay]]\nurl = \"{original}\"\n");
        std::fs::write(dir.relays(), &manual).unwrap();
        let path = tmp.path().join("own-relay.toml");
        let (selected, selection) = watch::channel(None);
        let mut worker = Worker {
            endpoint: ep.clone(),
            dns: Some(RelayDns::default()),
            path: path.clone(),
            selected,
            base: BTreeSet::from([original.clone()]),
            active: None,
        };
        // Der reguläre Verbindungscheck muss dieselben Zertifikate ablehnen.
        assert!(worker.connect(own.clone(), true).await.is_err());
        assert!(connected(&ep, &original));
        assert!(!path.exists());
        worker.activate(own.clone(), true).await.unwrap();
        assert!(connected(&ep, &own));
        assert_eq!(
            load_toml::<Preference>(&path).unwrap().url,
            Some(own.to_string())
        );

        let (changes, requests) = mpsc::channel(1);
        let task = tokio::spawn(worker.run(dir.relays(), requests, None));
        let control = RelayControl {
            selection,
            changes,
            task,
        };
        assert_eq!(control.status(&ep), (Some(own.to_string()), true));
        server.shutdown().await.unwrap();
        wait_connected(&ep, &original).await.unwrap();
        assert_eq!(control.status(&ep), (Some(own.to_string()), false));
        control.disconnect().await.unwrap();
        assert_eq!(control.status(&ep), (None, false));
        assert!(load_toml::<Preference>(&path).unwrap().url.is_none());
        assert_eq!(std::fs::read_to_string(dir.relays()).unwrap(), manual);
        control.stop();
        ep.close().await;
    }
}
