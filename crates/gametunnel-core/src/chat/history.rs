//! Eine UTF-8-Textdatei pro Gegenstelle, je Nachricht eine JSON-Zeile.
//! Kein Abgleich des Verlaufs. Nur die beiden lokalen Kopien kennen den Text.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use iroh::EndpointId;
use tokio_util::sync::CancellationToken;

use super::{ChatError, ChatMessage, clean};
use crate::config::{ConfigDir, create_config_dir};

const MAX_MESSAGES: usize = 200;
const MAX_BYTES: u64 = 1_200_000;

#[derive(Clone)]
pub(super) struct History(Arc<Mutex<ConfigDir>>);

pub(super) enum Edit {
    Read,
    Append {
        text: String,
        mine: bool,
        session: CancellationToken,
    },
    Delete(String),
    Clear,
}

impl History {
    pub fn new(dir: ConfigDir) -> Self {
        Self(Arc::new(Mutex::new(dir)))
    }

    pub async fn apply(&self, id: EndpointId, edit: Edit) -> Result<Vec<ChatMessage>, ChatError> {
        let dir = self.0.clone();
        tokio::task::spawn_blocking(move || {
            // Der Schreibzugriff wird mit dem Löschen und dem Entfernen eines Freundes
            // serialisiert. Eine alte, beendete Sitzung legt die Datei nie wieder an.
            let lock = dir.lock().map_err(|_| ChatError::Storage)?;
            let chats = lock.path().join("chats");
            let path = chats.join(format!("{id}.txt"));
            let mut messages = if matches!(edit, Edit::Clear) {
                Vec::new()
            } else {
                read(&path)?
            };
            match edit {
                Edit::Read => return Ok(messages),
                Edit::Clear => {}
                Edit::Delete(msg_id) => messages.retain(|m| m.id != msg_id),
                Edit::Append {
                    text,
                    mine,
                    session,
                } => {
                    if session.is_cancelled() {
                        return Err(ChatError::Unavailable);
                    }
                    if messages.len() == MAX_MESSAGES {
                        messages.remove(0);
                    }
                    let mut uid = [0; 16];
                    getrandom::fill(&mut uid).map_err(|_| ChatError::Storage)?;
                    messages.push(ChatMessage {
                        id: format!("{:032x}", u128::from_be_bytes(uid)),
                        timestamp: SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_millis() as u64,
                        text,
                        mine,
                    });
                }
            }
            save(&chats, &path, &messages)?;
            Ok(messages)
        })
        .await
        .map_err(|_| ChatError::Storage)?
    }
}

fn save(dir: &Path, path: &Path, messages: &[ChatMessage]) -> Result<(), ChatError> {
    if messages.is_empty() {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(ChatError::Storage),
        };
    }

    create_config_dir(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    let mut data = Vec::new();
    for msg in messages {
        serde_json::to_writer(&mut data, msg).map_err(|_| ChatError::Storage)?;
        data.push(b'\n');
    }
    file.write_all(&data)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|_| ChatError::Storage)?;
    Ok(())
}

fn read(path: &Path) -> Result<Vec<ChatMessage>, ChatError> {
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(ChatError::Storage),
    };
    let mut data = String::new();
    file.take(MAX_BYTES + 1).read_to_string(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(ChatError::Storage);
    }
    let mut messages: Vec<ChatMessage> = Vec::new();
    for line in data.lines() {
        let msg: ChatMessage = serde_json::from_str(line).map_err(|_| ChatError::Storage)?;
        if msg.timestamp > 8_640_000_000_000_000
            || messages.iter().any(|line| line.id == msg.id)
            || messages.len() >= MAX_MESSAGES
            || msg.id.len() != 32
            || !msg.id.bytes().all(|c| c.is_ascii_hexdigit())
            || clean(&msg.text).ok() != Some(msg.text.as_str())
        {
            return Err(ChatError::Storage);
        }
        messages.push(msg);
    }
    Ok(messages)
}

impl From<std::io::Error> for ChatError {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    #[test]
    fn corrupted_dates_and_duplicate_ids_reject_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("chat.txt");
        let mut msg = ChatMessage {
            id: "a".repeat(32),
            text: "Los".into(),
            mine: false,
            timestamp: 123,
        };
        let line = serde_json::to_string(&msg).unwrap();
        std::fs::write(&path, format!("{line}\n{line}\n")).unwrap();
        assert!(read(&path).is_err());
        msg.timestamp = u64::MAX;
        std::fs::write(&path, serde_json::to_string(&msg).unwrap()).unwrap();
        assert!(read(&path).is_err());
    }

    #[tokio::test]
    async fn revoked_session_cannot_recreate_deleted_messages() {
        let tmp = tempfile::tempdir().unwrap();
        let history = History::new(ConfigDir::new(tmp.path()));
        let peer = SecretKey::generate().public();
        let session = CancellationToken::new();
        let text = "Freund".to_string();
        let append = || Edit::Append {
            text: text.clone(),
            mine: false,
            session: session.clone(),
        };
        history.apply(peer, append()).await.unwrap();
        session.cancel();
        history.apply(peer, Edit::Clear).await.unwrap();
        assert!(history.apply(peer, append()).await.is_err());
        assert!(history.apply(peer, Edit::Read).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn history_is_bounded_and_clear_works_even_for_a_damaged_file() {
        let tmp = tempfile::tempdir().unwrap();
        let history = History::new(ConfigDir::new(tmp.path()));
        let id = SecretKey::generate().public();
        let dir = tmp.path().join("chats");
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join(format!("{id}.txt"));
        let lines = (0..MAX_MESSAGES)
            .map(|i| {
                serde_json::to_string(&ChatMessage {
                    id: format!("{i:032x}"),
                    text: i.to_string(),
                    timestamp: 1,
                    mine: false,
                })
                .unwrap()
            })
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, lines).unwrap();
        let history_copy = History::new(ConfigDir::new(tmp.path()));
        let messages = history_copy
            .apply(
                id,
                Edit::Append {
                    text: "Hallo\n🌗".to_owned(),
                    mine: true,
                    session: CancellationToken::new(),
                },
            )
            .await
            .unwrap();
        assert_eq!(messages.len(), MAX_MESSAGES);
        let messages = history.apply(id, Edit::Read).await.unwrap();
        assert_eq!(messages[0].text, "1");
        assert_eq!(messages.last().unwrap().text, "Hallo\n🌗");
        std::fs::write(&path, "kaputt").unwrap();
        assert!(history.apply(id, Edit::Read).await.is_err());
        history.apply(id, Edit::Clear).await.unwrap();
        assert!(!path.exists());
    }
}
