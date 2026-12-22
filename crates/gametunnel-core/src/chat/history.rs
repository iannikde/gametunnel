//! Eine verschlüsselte Textdatei je Kontakt. Nur der aktuelle Benutzer
//! kann den zufälligen lokalen Schlüssel über den Systemspeicher laden.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use iroh::EndpointId;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use super::{ChatError, ChatMessage, cipher::Key, clean, device};
use crate::config::{ConfigDir, create_config_dir};

const MAX_MESSAGES: usize = 200;
const MAX_BYTES: usize = 1_200_000;
const MAX_FILE: usize = MAX_BYTES * 4 / 3 + 128;
const MAX_KEY: usize = 16 * 1024;
const KEY_FILE: &str = "device.key";

#[derive(Clone)]
pub(super) struct History(Arc<Mutex<Files>>);

struct Files {
    dir: PathBuf,
    temporary: bool,
    key: Option<(Vec<u8>, Key)>,
}

pub(super) type Saved = Vec<ChatMessage>;

pub(super) enum Edit {
    Read,
    Prepare,
    Append {
        text: String,
        mine: bool,
        session: CancellationToken,
    },
    Delete(String),
    Clear,
    Forget,
}

impl History {
    pub fn new(dir: ConfigDir, temporary: bool) -> Self {
        Self(Arc::new(Mutex::new(Files {
            dir: dir.path().join("chats"),
            temporary,
            key: None,
        })))
    }

    pub async fn apply(&self, id: EndpointId, edit: Edit) -> Result<Saved, ChatError> {
        let files = self.0.clone();
        tokio::task::spawn_blocking(move || {
            files
                .lock()
                .map_err(|_| ChatError::Storage)?
                .apply(id, edit)
        })
        .await
        .map_err(|_| ChatError::Storage)?
    }
}

impl Files {
    fn path(&self, id: EndpointId) -> PathBuf {
        // Eigener Dateityp. Frühere .txt-Dateien bleiben unberührt.
        self.dir.join(format!("{id}.gtchat"))
    }

    fn key(&mut self) -> Result<&Key, ChatError> {
        let path = self.dir.join(KEY_FILE);
        let blob = read_bytes(&path, MAX_KEY).map_err(|_| ChatError::DeviceKey)?;
        if let Some((cached, _)) = &self.key {
            if blob.as_deref() != Some(cached) {
                return Err(ChatError::DeviceKey);
            }
        } else {
            let item = match blob {
                Some(blob) => {
                    let secret = device::unwrap(&blob, self.temporary)?;
                    (blob.to_vec(), Key::from_secret(&secret))
                }
                None => self.create_key(&path)?,
            };
            self.key = Some(item);
        }
        self.key
            .as_ref()
            .map(|(_, key)| key)
            .ok_or(ChatError::DeviceKey)
    }

    fn create_key(&self, path: &Path) -> Result<(Vec<u8>, Key), ChatError> {
        create_config_dir(&self.dir)?;
        // Bei verlorenem Schlüssel niemals einen vorhandenen Verlauf überschreiben.
        for entry in std::fs::read_dir(&self.dir)? {
            if entry?.path().extension().is_some_and(|ext| ext == "gtchat") {
                return Err(ChatError::DeviceKey);
            }
        }
        let mut secret = Zeroizing::new([0; 32]);
        getrandom::fill(secret.as_mut()).map_err(|_| ChatError::DeviceKey)?;
        let blob = device::wrap(&secret, self.temporary)?;
        if let Err(error) = write(path, &blob, true) {
            // Nach einem Fehler beim Verzeichnis-Sync könnte die Referenz bereits
            // veröffentlicht sein. Nur ungenutzte Schlüsselbundeinträge aufräumen.
            if let Ok(saved) = read_bytes(path, MAX_KEY)
                && saved.as_deref() != Some(&blob)
            {
                let _ = device::remove(&blob, self.temporary);
            }
            return Err(error);
        }
        Ok((blob, Key::from_secret(&secret)))
    }

    fn apply(&mut self, id: EndpointId, edit: Edit) -> Result<Saved, ChatError> {
        let messages = match edit {
            Edit::Read => self.read(id)?,
            Edit::Prepare => {
                self.key()?;
                self.read(id)?;
                Vec::new()
            }
            Edit::Forget | Edit::Clear => {
                remove(&self.path(id))?;
                Vec::new()
            }
            Edit::Delete(msg_id) => {
                let mut messages = self.read(id)?;
                messages.retain(|m| m.id != msg_id);
                self.save(id, &messages)?;
                messages
            }
            Edit::Append {
                text,
                mine,
                session,
            } => {
                let mut messages = self.read(id)?;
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
                self.save(id, &messages)?;
                messages
            }
        };
        Ok(messages)
    }

    fn read(&mut self, id: EndpointId) -> Result<Vec<ChatMessage>, ChatError> {
        let Some(data) = read_bytes(&self.path(id), MAX_FILE)? else {
            return Ok(Vec::new());
        };
        parse(&self.key()?.decrypt(id, &data)?)
    }

    fn save(&mut self, id: EndpointId, messages: &[ChatMessage]) -> Result<(), ChatError> {
        let path = self.path(id);
        if messages.is_empty() {
            return remove(&path);
        }
        create_config_dir(&self.dir)?;
        let mut data = Zeroizing::new(Vec::new());
        for msg in messages {
            serde_json::to_writer(&mut *data, msg).map_err(|_| ChatError::Storage)?;
            data.push(b'\n');
        }
        if data.len() > MAX_BYTES {
            return Err(ChatError::Storage);
        }
        write(&path, &self.key()?.encrypt(id, &data)?, false)
    }
}

fn remove(path: &Path) -> Result<(), ChatError> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ChatError::Storage),
    }
}

fn write(path: &Path, data: &[u8], create: bool) -> Result<(), ChatError> {
    let dir = path.parent().ok_or(ChatError::Storage)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    if create {
        file.persist_noclobber(path)
            .map_err(|_| ChatError::Storage)?;
    } else {
        file.persist(path).map_err(|_| ChatError::Storage)?;
    }
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}

fn read_bytes(path: &Path, limit: usize) -> Result<Option<Zeroizing<Vec<u8>>>, ChatError> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() <= limit as u64 => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => return Err(ChatError::Storage),
    }
    let mut data = Zeroizing::new(Vec::new());
    std::fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    if data.len() > limit {
        return Err(ChatError::Storage);
    }
    Ok(Some(data))
}

fn parse(data: &[u8]) -> Result<Vec<ChatMessage>, ChatError> {
    if data.len() > MAX_BYTES {
        return Err(ChatError::Storage);
    }
    let data = std::str::from_utf8(data).map_err(|_| ChatError::Storage)?;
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

    fn append(text: &str) -> Edit {
        Edit::Append {
            text: text.into(),
            mine: true,
            session: CancellationToken::new(),
        }
    }

    #[tokio::test]
    async fn encrypted_history_reopens_and_binds_contact_and_device() {
        let tmp = tempfile::tempdir().unwrap();
        let start = || History::new(ConfigDir::new(tmp.path()), true);
        let a = SecretKey::generate().public();
        let b = SecretKey::generate().public();
        let dir = tmp.path().join("chats");
        let text = "P2P-Nachricht 🌘, nur lokal verschlüsselt";
        let history = start();
        history.apply(a, append(text)).await.unwrap();
        history.apply(b, append("Zweiter Kontakt")).await.unwrap();
        let file = dir.join(format!("{a}.gtchat"));
        let first = std::fs::read(&file).unwrap();
        assert!(first.starts_with(b"GTCHAT2:"));
        for entry in std::fs::read_dir(&dir).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(!bytes.windows(text.len()).any(|w| w == text.as_bytes()));
        }
        let reopened = start();
        assert_eq!(reopened.apply(a, Edit::Read).await.unwrap()[0].text, text);
        std::fs::copy(&file, dir.join(format!("{b}.gtchat"))).unwrap();
        assert!(reopened.apply(b, Edit::Read).await.is_err());
        let mut damaged = first.clone();
        damaged[25] ^= 1;
        std::fs::write(&file, &damaged).unwrap();
        assert!(
            reopened
                .apply(a, append("niemals überschreiben"))
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&file).unwrap(), damaged);
        std::fs::write(&file, &first).unwrap();
        let key = dir.join(KEY_FILE);
        let original = std::fs::read(&key).unwrap();
        std::fs::write(&key, b"kaputt").unwrap();
        assert!(matches!(
            start().apply(a, append("kein Fallback")).await,
            Err(ChatError::DeviceKey)
        ));
        assert!(history.apply(a, append("im Cache")).await.is_err());
        std::fs::remove_file(&key).unwrap();
        assert!(matches!(
            start().apply(b, append("kein Ersatz")).await,
            Err(ChatError::DeviceKey)
        ));
        assert!(!key.exists());
        assert_eq!(std::fs::read(&file).unwrap(), first);
        std::fs::write(&key, original).unwrap();
        assert_eq!(start().apply(a, Edit::Read).await.unwrap()[0].text, text);
    }

    #[tokio::test]
    async fn legacy_files_are_not_opened_or_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("chats");
        std::fs::create_dir(&dir).unwrap();
        let id = SecretKey::generate().public();
        let legacy = dir.join(format!("{id}.txt"));
        std::fs::write(&legacy, b"alt").unwrap();
        let history = History::new(ConfigDir::new(tmp.path()), true);
        assert!(history.apply(id, Edit::Read).await.unwrap().is_empty());
        history.apply(id, append("neu")).await.unwrap();
        history.apply(id, Edit::Clear).await.unwrap();
        assert_eq!(std::fs::read(&legacy).unwrap(), b"alt");
    }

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
        assert!(parse(&std::fs::read(&path).unwrap()).is_err());
        msg.timestamp = u64::MAX;
        std::fs::write(&path, serde_json::to_string(&msg).unwrap()).unwrap();
        assert!(parse(&std::fs::read(&path).unwrap()).is_err());
    }

    #[tokio::test]
    async fn revoked_session_cannot_recreate_deleted_messages() {
        let tmp = tempfile::tempdir().unwrap();
        let history = History::new(ConfigDir::new(tmp.path()), true);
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
        let id = SecretKey::generate().public();
        let history = History::new(ConfigDir::new(tmp.path()), true);
        let path = tmp.path().join("chats").join(format!("{id}.gtchat"));
        let messages = (0..MAX_MESSAGES)
            .map(|i| ChatMessage {
                id: format!("{i:032x}"),
                text: i.to_string(),
                timestamp: 1,
                mine: false,
            })
            .collect::<Vec<_>>();
        history.0.lock().unwrap().save(id, &messages).unwrap();
        let reopened = History::new(ConfigDir::new(tmp.path()), true);
        let messages = reopened.apply(id, append("Hallo\n🌗")).await.unwrap();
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
