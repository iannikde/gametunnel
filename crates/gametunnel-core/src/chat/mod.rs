//! Optionaler Direktchat für angemeldete Freunde. Der Steuerkanal trägt nur
//! die Aushandlung, der separate Nachrichtenkanal hat keine Relay-Transporte.

mod history;
mod password;
mod transport;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use iroh::{EndpointId, endpoint::Connection};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::{Notify, RwLock, broadcast, mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::config::ConfigDir;
use crate::paths::watch_path_switches;
use history::{Edit, History, Saved};

const MAX_CHARS: usize = 1_000;

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatStatus {
    Offline,
    Unsupported,
    Relay,
    Direct,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatProtection {
    Plain,
    Locked,
    Unlocked,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub text: String,
    pub mine: bool,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub timestamp: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Serialize)]
pub struct ChatView {
    pub status: ChatStatus,
    pub protection: ChatProtection,
    pub messages: Vec<ChatMessage>,
}

/// Benachrichtigungen enthalten bewusst weder Text noch Vorschau.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
#[derive(Clone, Serialize)]
pub struct ChatChanged {
    pub id: String,
    pub incoming: bool,
}

#[derive(Debug, Error)]
pub enum ChatError {
    #[error("Entsperre deine Chats, um Nachrichten zu schreiben und zu empfangen.")]
    Locked,
    #[error("Die andere Person hat ihre Chats gesperrt. Sende die Nachricht später erneut.")]
    PeerLocked,
    #[error("Wähle für den Chat ein Passwort mit 12 bis 256 Zeichen.")]
    PasswordLength,
    #[error("Das Passwort ist falsch oder die lokale Schutzdatei ist beschädigt.")]
    WrongPassword,
    #[error(
        "Die Schutzdatei fehlt. Stelle den vollständigen Ordner chats aus deiner Sicherung wieder her."
    )]
    MissingHeader,
    #[error("Deine Chats sind bereits mit einem Passwort geschützt.")]
    AlreadyProtected,
    #[error(
        "Die Umstellung ist unvollständig. Dateien können noch lesbar sein. Prüfe den Speicherplatz und entsperre erneut."
    )]
    Migration,
    #[error("Schreibe 1 bis 1.000 Zeichen ohne Steuerzeichen.")]
    Invalid,
    #[error("Zum Schreiben braucht ihr beide eine direkte Verbindung und eine Version mit Chat.")]
    Unavailable,
    #[error("Kein direkter Chatkanal möglich. Prüft eure Verbindung und versucht es erneut.")]
    NoPath,
    #[error(
        "Die Zustellung wurde nicht bestätigt. Prüfe bei deinem Freund, ob die Nachricht angekommen ist."
    )]
    Unconfirmed,
    #[error("Der lokale Chatverlauf konnte nicht gelesen oder gespeichert werden.")]
    Storage,
    #[error("Die Nachricht ist angekommen, konnte aber auf diesem PC nicht gespeichert werden.")]
    LocalCopy,
    #[error("Bitte warte, bis die vorige Nachricht gesendet wurde.")]
    Busy,
}

fn clean(text: &str) -> Result<&str, ChatError> {
    let text = text.trim();
    if text.is_empty()
        || text.chars().count() > MAX_CHARS
        || text.chars().any(|c| c.is_control() && c != '\n')
    {
        Err(ChatError::Invalid)
    } else {
        Ok(text)
    }
}

struct Outgoing {
    text: String,
    reply: oneshot::Sender<Result<Saved, ChatError>>,
}

struct Peer {
    conn: Connection,
    supported: bool,
    out: mpsc::Sender<Outgoing>,
    cancel: CancellationToken,
}

impl Peer {
    fn status(&self) -> ChatStatus {
        if self.cancel.is_cancelled() || self.conn.close_reason().is_some() {
            ChatStatus::Offline
        } else if !self.supported {
            ChatStatus::Unsupported
        } else if transport::direct_addr(&self.conn).is_some() {
            ChatStatus::Direct
        } else {
            ChatStatus::Relay
        }
    }
}

type Peers = HashMap<usize, Peer>;

#[derive(Clone)]
pub struct Chat {
    pub(crate) enabled: bool,
    history: History,
    delivery: Arc<RwLock<()>>,
    peers: Arc<Mutex<Peers>>,
    events: broadcast::Sender<ChatChanged>,
}

impl Chat {
    pub(crate) fn new(dir: ConfigDir, enabled: bool) -> Self {
        Self {
            enabled,
            history: History::new(dir),
            delivery: Arc::default(),
            peers: Arc::default(),
            events: broadcast::channel(128).0,
        }
    }

    fn peers(&self) -> MutexGuard<'_, Peers> {
        self.peers.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ChatChanged> {
        self.events.subscribe()
    }

    fn notify(&self, id: EndpointId, incoming: bool) {
        let _ = self.events.send(ChatChanged {
            id: id.to_string(),
            incoming,
        });
    }

    pub fn status(&self, id: EndpointId) -> ChatStatus {
        self.peers()
            .values()
            .filter(|p| p.conn.remote_id() == id)
            .map(Peer::status)
            .max()
            .unwrap_or(ChatStatus::Offline)
    }

    async fn edit(&self, id: EndpointId, edit: Edit) -> Result<ChatView, ChatError> {
        let changed = !matches!(edit, Edit::Read);
        let saved = self.history.apply(id, edit).await?;
        if changed {
            self.notify(id, false);
        }
        Ok(ChatView {
            protection: saved.protection,
            status: self.status(id),
            messages: saved.messages,
        })
    }

    pub async fn protect(&self, id: EndpointId, password: String) -> Result<ChatView, ChatError> {
        self.edit(id, Edit::Protect(Zeroizing::new(password))).await
    }

    pub async fn unlock(&self, id: EndpointId, password: String) -> Result<ChatView, ChatError> {
        self.edit(id, Edit::Unlock(Zeroizing::new(password))).await
    }

    pub async fn lock(&self, id: EndpointId) -> Result<ChatView, ChatError> {
        // Erst nach der letzten ausstehenden Zustellung den Schlüssel verwerfen.
        let _guard = self.delivery.write().await;
        self.edit(id, Edit::Lock).await
    }

    pub async fn view(&self, id: EndpointId) -> Result<ChatView, ChatError> {
        self.edit(id, Edit::Read).await
    }

    pub async fn delete(&self, id: EndpointId, message_id: &str) -> Result<ChatView, ChatError> {
        self.edit(id, Edit::Delete(message_id.to_owned())).await
    }

    pub async fn clear(&self, id: EndpointId) -> Result<ChatView, ChatError> {
        self.edit(id, Edit::Clear).await
    }

    pub async fn forget(&self, id: EndpointId) -> Result<(), ChatError> {
        for peer in self.peers().values().filter(|p| p.conn.remote_id() == id) {
            peer.cancel.cancel();
        }
        self.edit(id, Edit::Forget).await?;
        Ok(())
    }

    pub async fn send(&self, id: EndpointId, text: String) -> Result<ChatView, ChatError> {
        let text = clean(&text)?.to_owned();
        let _guard = self.delivery.read().await;
        if self.view(id).await?.protection == ChatProtection::Locked {
            return Err(ChatError::Locked);
        }
        let out = self
            .peers()
            .values()
            .find(|p| p.conn.remote_id() == id && p.status() == ChatStatus::Direct)
            .map(|p| p.out.clone())
            .ok_or(ChatError::Unavailable)?;
        let (reply, rx) = oneshot::channel();
        out.try_send(Outgoing { text, reply })
            .map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => ChatError::Busy,
                mpsc::error::TrySendError::Closed(_) => ChatError::Unavailable,
            })?;
        let saved = tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| ChatError::Unconfirmed)?
            .map_err(|_| ChatError::Unconfirmed)??;
        Ok(ChatView {
            protection: saved.protection,
            status: self.status(id),
            messages: saved.messages,
        })
    }

    /// Die Aufgabe gehört der angemeldeten Sitzung und lebt nie länger als diese.
    pub(crate) async fn run(
        &self,
        conn: &Connection,
        host: bool,
        supported: bool,
        parent: &CancellationToken,
    ) {
        if !self.enabled {
            return std::future::pending().await;
        }
        let (out, rx) = mpsc::channel(1);
        let cancel = parent.child_token();
        let peer = Peer {
            conn: conn.clone(),
            supported,
            out,
            cancel: cancel.clone(),
        };
        self.peers().insert(conn.stable_id(), peer);
        let active = Active {
            chat: self,
            conn,
            cancel,
            activity: Notify::new(),
        };
        self.notify(conn.remote_id(), false);
        if supported {
            let paths = watch_path_switches(conn.clone(), |_| self.notify(conn.remote_id(), false));
            tokio::select! {
                _ = active.cancel.cancelled() => {},
                _ = paths => {},
                _ = active.serve(host, rx) => {},
            }
            // Auch ein kaputter Chatkanal darf die Spielverbindung nicht beenden.
            if let Some(peer) = self.peers().get_mut(&conn.stable_id()) {
                peer.supported = false;
            }
            self.notify(conn.remote_id(), false);
        }
        std::future::pending().await
    }
}

struct Active<'a> {
    chat: &'a Chat,
    conn: &'a Connection,
    activity: Notify,
    cancel: CancellationToken,
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.chat.peers().remove(&self.conn.stable_id());
        self.chat.notify(self.conn.remote_id(), false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn text_length_is_in_unicode_characters() {
        assert_eq!(clean("  🎮\nHi ").unwrap(), "🎮\nHi");
        assert!(clean(&"🎮".repeat(1000)).is_ok());
        for text in ["  ", "a\0b", &"x".repeat(1001)] {
            assert!(clean(text).is_err());
        }
    }
}
