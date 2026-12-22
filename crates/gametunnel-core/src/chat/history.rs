//! Eine UTF-8-Textdatei pro Gegenstelle. Auf Wunsch verschlüsselt ein eigenes
//! Passwort alle lokalen Verläufe. Alte Nachrichten verlassen diesen PC nie.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use iroh::EndpointId;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use super::password::{self, Key};
use super::{ChatError, ChatMessage, ChatProtection, clean};
use crate::config::{ConfigDir, create_config_dir};

const MAX_MESSAGES: usize = 200;
const MAX_BYTES: usize = 1_200_000;
// Base64, Versionskennung, Nonce und Authentifizierungstag.
const MAX_FILE: usize = MAX_BYTES * 4 / 3 + 128;
const HEADER: &str = "protection";
const PENDING: &str = "protection.pending";

#[derive(Clone)]
pub(super) struct History(Arc<Mutex<Files>>);

struct Files {
    dir: PathBuf,
    protected: bool,
    checked: bool,
    key: Option<Key>,
}

pub(super) struct Saved {
    pub messages: Vec<ChatMessage>,
    pub protection: ChatProtection,
}

pub(super) enum Edit {
    Read,
    Append {
        text: String,
        mine: bool,
        session: CancellationToken,
    },
    Delete(String),
    Clear,
    Forget,
    Protect(Zeroizing<String>),
    Unlock(Zeroizing<String>),
    Lock,
}

impl History {
    pub fn new(dir: ConfigDir) -> Self {
        Self(Arc::new(Mutex::new(Files {
            dir: dir.path().join("chats"),
            protected: false,
            checked: false,
            key: None,
        })))
    }

    pub async fn apply(&self, id: EndpointId, edit: Edit) -> Result<Saved, ChatError> {
        let files = self.0.clone();
        tokio::task::spawn_blocking(move || {
            // Entsperren, Umstellung, Schreiben und Löschen teilen dieselbe
            // Sperre. Nur der blockierende Arbeitsthread berührt die Platte.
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
        self.dir.join(format!("{id}.txt"))
    }

    fn protection(&self) -> ChatProtection {
        if self.key.is_some() {
            ChatProtection::Unlocked
        } else if self.protected {
            ChatProtection::Locked
        } else {
            ChatProtection::Plain
        }
    }

    fn apply(&mut self, id: EndpointId, edit: Edit) -> Result<Saved, ChatError> {
        let path = self.path(id);
        if matches!(edit, Edit::Lock) {
            self.key = None;
        }
        // Fehlt die Datei während der Sitzung, nie auf Klartext zurückfallen.
        if !self.protected {
            self.protected =
                self.dir.join(HEADER).try_exists()? || self.dir.join(PENDING).try_exists()?;
            if !self.checked && !self.protected && self.dir.try_exists()? {
                // Auch nach einer unvollständigen Wiederherstellung aus einem
                // Backup dürfen neue Nachrichten nicht im Klartext landen.
                for (_, file) in self.chat_files()? {
                    if password::file_is_encrypted(&file)? {
                        self.protected = true;
                        break;
                    }
                }
            }
            self.checked = true;
        }
        let messages = match edit {
            Edit::Protect(password) => {
                self.protect(&password)?;
                self.read(id)?
            }
            Edit::Unlock(password) => {
                self.unlock(&password)?;
                self.read(id)?
            }
            Edit::Lock if !self.protected => return Err(ChatError::Unavailable),
            Edit::Lock => Vec::new(),
            Edit::Forget => {
                remove(&path)?;
                Vec::new()
            }
            Edit::Read if self.protection() == ChatProtection::Locked => Vec::new(),
            _ if self.protection() == ChatProtection::Locked => return Err(ChatError::Locked),
            Edit::Read => self.read(id)?,
            Edit::Clear => {
                remove(&path)?;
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
        Ok(Saved {
            messages,
            protection: self.protection(),
        })
    }

    fn read(&self, id: EndpointId) -> Result<Vec<ChatMessage>, ChatError> {
        let Some(data) = read_bytes(&self.path(id), MAX_FILE)? else {
            return Ok(Vec::new());
        };
        if let Some(key) = &self.key {
            parse(&key.decrypt(id, &data)?)
        } else {
            parse(&data)
        }
    }

    fn save(&self, id: EndpointId, messages: &[ChatMessage]) -> Result<(), ChatError> {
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
        if let Some(key) = &self.key {
            write(&path, &key.encrypt(id, &data)?, false)
        } else {
            write(&path, &data, false)
        }
    }

    fn protect(&mut self, password: &str) -> Result<(), ChatError> {
        if self.protected {
            return Err(ChatError::AlreadyProtected);
        }
        let (key, header) = Key::create(password)?;
        create_config_dir(&self.dir)?;
        // Alle Verläufe prüfen, bevor die erste Datei ersetzt wird.
        for (_, path) in self.chat_files()? {
            let bytes = read_bytes(&path, MAX_FILE)?.ok_or(ChatError::Storage)?;
            parse(&bytes)?;
        }
        write(&self.dir.join(PENDING), &header, true)?;
        self.protected = true;
        self.migrate(&key)?;
        self.key = Some(key);
        Ok(())
    }

    fn unlock(&mut self, password: &str) -> Result<(), ChatError> {
        let header = self.dir.join(HEADER);
        let pending = self.dir.join(PENDING);
        let resume = pending.try_exists()?;
        if resume && header.try_exists()? {
            return Err(ChatError::Storage);
        }
        let bytes = read_bytes(if resume { &pending } else { &header }, 128)?
            .ok_or(ChatError::MissingHeader)?;
        let key = Key::unlock(password, &bytes)?;
        if resume {
            self.migrate(&key)?;
        }
        self.key = Some(key);
        Ok(())
    }

    fn chat_files(&self) -> Result<Vec<(EndpointId, PathBuf)>, ChatError> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let path = entry?.path();
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(id) = name.parse::<EndpointId>() else {
                continue;
            };
            if self.path(id) != path {
                continue;
            }
            files.push((id, path));
        }
        Ok(files)
    }

    fn migrate(&self, key: &Key) -> Result<(), ChatError> {
        // Nach einem Abbruch bleibt die Sperre aktiv. Erst mit dem richtigen
        // Passwort prüfen wir fertige Dateien und setzen die Umstellung fort.
        self.finish_migration(key).map_err(|_| ChatError::Migration)
    }

    fn finish_migration(&self, key: &Key) -> Result<(), ChatError> {
        // Die Verzeichnisliste einlesen, bevor darin Dateien ersetzt werden.
        for (id, path) in self.chat_files()? {
            let data = read_bytes(&path, MAX_FILE)?.ok_or(ChatError::Storage)?;
            if password::encrypted(&data) {
                parse(&key.decrypt(id, &data)?)?;
            } else {
                parse(&data)?;
                write(&path, &key.encrypt(id, &data)?, false)?;
            }
        }
        std::fs::rename(self.dir.join(PENDING), self.dir.join(HEADER))?;
        Ok(())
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

    const PASSWORD: &str = "  Mein Chatpasswort 🔒  ";

    fn append(text: &str) -> Edit {
        Edit::Append {
            text: text.into(),
            mine: true,
            session: CancellationToken::new(),
        }
    }

    #[tokio::test]
    async fn protection_covers_all_chats_and_survives_restart_and_deletion() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("chats");
        let start = || History::new(ConfigDir::new(tmp.path()));
        let a = SecretKey::generate().public();
        let b = SecretKey::generate().public();
        let path = dir.join(format!("{a}.txt"));
        let other = dir.join(format!("{b}.txt"));
        let chat = start();
        let first = chat
            .apply(a, append("Privat 🌒"))
            .await
            .unwrap()
            .messages
            .remove(0);
        chat.apply(b, append("Privat B")).await.unwrap();
        let protect = || Edit::Protect(Zeroizing::new(PASSWORD.to_owned()));
        let protected = chat.apply(a, protect()).await.unwrap();
        assert_eq!(protected.protection, ChatProtection::Unlocked);
        assert_eq!(protected.messages[0].id, first.id);
        let bytes = std::fs::read(&path).unwrap();
        chat.apply(a, append("Privat A")).await.unwrap();
        assert_ne!(bytes, std::fs::read(&path).unwrap());
        for entry in std::fs::read_dir(&dir).unwrap() {
            let file = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            assert!(password::encrypted(file.as_bytes()));
            for secret in ["Privat", "Chatpasswort", &first.id] {
                assert!(!file.contains(secret));
            }
        }
        drop(chat);
        let chat = start();
        let hidden = chat.apply(a, Edit::Read).await.unwrap();
        assert_eq!(hidden.protection, ChatProtection::Locked);
        assert!(hidden.messages.is_empty());
        assert!(matches!(
            chat.apply(b, protect()).await,
            Err(ChatError::AlreadyProtected)
        ));
        assert!(matches!(
            chat.apply(b, Edit::Clear).await,
            Err(ChatError::Locked)
        ));
        let unlock = |s: &str| Edit::Unlock(Zeroizing::new(s.to_owned()));
        assert!(matches!(
            chat.apply(a, unlock(PASSWORD.trim())).await,
            Err(ChatError::WrongPassword)
        ));
        assert!(matches!(
            chat.apply(b, append("Privat")).await,
            Err(ChatError::Locked)
        ));
        let opened = chat.apply(b, unlock(PASSWORD)).await.unwrap();
        assert_eq!(opened.messages[0].text, "Privat B");
        let after = chat.apply(a, Edit::Delete(first.id)).await.unwrap();
        assert_eq!(after.messages.len(), 1);
        assert_eq!(
            chat.apply(a, Edit::Read).await.unwrap().messages[0].text,
            "Privat A"
        );
        let data = std::fs::read(&path).unwrap();
        std::fs::write(&other, &data).unwrap();
        assert!(matches!(
            chat.apply(b, Edit::Read).await,
            Err(ChatError::Storage)
        ));
        let mut tampered = data;
        tampered[50] = if tampered[50] == b'A' { b'B' } else { b'A' };
        std::fs::write(&path, &tampered).unwrap();
        assert!(matches!(
            chat.apply(a, append("Neu")).await,
            Err(ChatError::Storage)
        ));
        assert_eq!(std::fs::read(&path).unwrap(), tampered);
        chat.apply(b, Edit::Clear).await.unwrap();
        chat.apply(a, Edit::Lock).await.unwrap();
        chat.apply(a, Edit::Forget).await.unwrap();
        assert!(!path.exists() && !other.exists());
        assert_eq!(
            start().apply(a, Edit::Read).await.unwrap().protection,
            ChatProtection::Locked
        );
    }

    #[tokio::test]
    async fn interrupted_migration_resumes_and_missing_header_never_creates_plaintext() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("chats");
        let start = || History::new(ConfigDir::new(tmp.path()));
        let a = SecretKey::generate().public();
        let b = SecretKey::generate().public();
        let chat = start();
        chat.apply(a, append("Erster")).await.unwrap();
        chat.apply(b, append("Zweiter")).await.unwrap();
        let path = dir.join(format!("{a}.txt"));
        let other = dir.join(format!("{b}.txt"));
        let plaintext = std::fs::read(&other).unwrap();
        chat.apply(a, Edit::Protect(Zeroizing::new(PASSWORD.to_owned())))
            .await
            .unwrap();
        drop(chat);
        // Der erste Kontakt ist bereits verschlüsselt, der zweite noch offen.
        let encrypted = std::fs::read(&path).unwrap();
        std::fs::rename(dir.join(HEADER), dir.join(PENDING)).unwrap();
        std::fs::write(&other, &plaintext).unwrap();
        let chat = start();
        assert_eq!(
            chat.apply(b, Edit::Read).await.unwrap().protection,
            ChatProtection::Locked
        );
        assert!(matches!(
            chat.apply(b, append("Nein")).await,
            Err(ChatError::Locked)
        ));
        let view = chat
            .apply(b, Edit::Unlock(Zeroizing::new(PASSWORD.to_owned())))
            .await
            .unwrap();
        assert_eq!(view.messages[0].text, "Zweiter");
        assert_ne!(std::fs::read(&other).unwrap(), plaintext);
        assert_eq!(std::fs::read(&path).unwrap(), encrypted);
        assert!(!dir.join(PENDING).exists());
        std::fs::remove_file(dir.join(HEADER)).unwrap();
        let c = SecretKey::generate().public();
        assert!(matches!(
            start().apply(c, append("Nein")).await,
            Err(ChatError::Locked)
        ));
        assert!(!dir.join(format!("{c}.txt")).exists());
    }

    #[test]
    fn password_limits_are_in_unicode_characters() {
        for invalid in ["🌘".repeat(11), "a".repeat(257), " ".repeat(12)] {
            assert!(matches!(
                Key::create(&invalid),
                Err(ChatError::PasswordLength)
            ));
        }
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
        assert!(
            history
                .apply(peer, Edit::Read)
                .await
                .unwrap()
                .messages
                .is_empty()
        );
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
        assert_eq!(messages.messages.len(), MAX_MESSAGES);
        let messages = history.apply(id, Edit::Read).await.unwrap().messages;
        assert_eq!(messages[0].text, "1");
        assert_eq!(messages.last().unwrap().text, "Hallo\n🌗");
        std::fs::write(&path, "kaputt").unwrap();
        assert!(history.apply(id, Edit::Read).await.is_err());
        history.apply(id, Edit::Clear).await.unwrap();
        assert!(!path.exists());
    }
}
