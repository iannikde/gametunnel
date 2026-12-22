//! Passwortschutz für einen lokalen Chatordner. Die Versionskennung legt auch
//! die Argon2-Parameter fest. Die Prüfung gelingt selbst bei leerem Verlauf.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::STANDARD};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use iroh::EndpointId;
use zeroize::Zeroizing;

use super::ChatError;

const PREFIX: &[u8] = b"GTCHAT1:";
const CHECK: &[u8] = b"gametunnel/chat/local/v1";
const SALT: usize = 16;
const NONCE: usize = 24;
const TAG: usize = 16;

/// Die Bibliothek löscht das Schlüsselmaterial beim Freigeben.
pub(super) struct Key(XChaCha20Poly1305);

fn random<const N: usize>() -> Result<[u8; N], ChatError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| ChatError::Storage)?;
    Ok(bytes)
}

fn encode(data: &[u8]) -> Vec<u8> {
    [PREFIX, STANDARD.encode(data).as_bytes()].concat()
}

fn decode(data: &[u8]) -> Result<Vec<u8>, ChatError> {
    STANDARD
        .decode(data.strip_prefix(PREFIX).ok_or(ChatError::Storage)?)
        .map_err(|_| ChatError::Storage)
}

impl Key {
    fn derive(password: &str, salt: &[u8]) -> Result<Self, ChatError> {
        if !(12..=256).contains(&password.chars().count()) || password.trim().is_empty() {
            return Err(ChatError::PasswordLength);
        }
        // RFC 9106, Abschnitt 4, zweite Empfehlung. Die Datei darf den Aufwand
        // für das Entsperren nicht über frei wählbare Parameter bestimmen.
        let params = Params::new(65536, 3, 4, Some(32)).map_err(|_| ChatError::Storage)?;
        let mut bytes = Zeroizing::new([0; 32]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.as_bytes(), salt, bytes.as_mut())
            .map_err(|_| ChatError::Storage)?;
        Ok(Self(XChaCha20Poly1305::new((&*bytes).into())))
    }

    pub fn create(password: &str) -> Result<(Self, Vec<u8>), ChatError> {
        let salt = random::<SALT>()?;
        let key = Self::derive(password, &salt)?;
        let proof = key.seal(CHECK, &[])?;
        Ok((key, encode(&[salt.as_slice(), &proof].concat())))
    }

    pub fn unlock(password: &str, header: &[u8]) -> Result<Self, ChatError> {
        let data = decode(header)?;
        if data.len() != SALT + NONCE + TAG {
            return Err(ChatError::Storage);
        }
        let (salt, proof) = data.split_at(SALT);
        let key = Self::derive(password, salt)?;
        key.open(CHECK, proof)
            .map_err(|_| ChatError::WrongPassword)?;
        Ok(key)
    }

    fn seal(&self, aad: &[u8], msg: &[u8]) -> Result<Vec<u8>, ChatError> {
        let nonce = random::<NONCE>()?;
        let ciphertext = self
            .0
            .encrypt((&nonce).into(), Payload { msg, aad })
            .map_err(|_| ChatError::Storage)?;
        Ok([nonce.as_slice(), &ciphertext].concat())
    }

    fn open(&self, aad: &[u8], data: &[u8]) -> Result<Zeroizing<Vec<u8>>, ChatError> {
        let (nonce, msg) = data.split_at_checked(NONCE).ok_or(ChatError::Storage)?;
        self.0
            .decrypt(XNonce::from_slice(nonce), Payload { msg, aad })
            .map(Zeroizing::new)
            .map_err(|_| ChatError::Storage)
    }

    // Die gebundene Kontakt-ID verhindert, dass vertauschte Dateien als
    // Nachrichten eines anderen Freundes im Chat erscheinen.
    pub fn encrypt(&self, id: EndpointId, text: &[u8]) -> Result<Vec<u8>, ChatError> {
        Ok(encode(&self.seal(id.as_bytes(), text)?))
    }

    pub fn decrypt(&self, id: EndpointId, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, ChatError> {
        self.open(id.as_bytes(), &decode(data)?)
    }
}

pub(super) fn encrypted(data: &[u8]) -> bool {
    data.starts_with(PREFIX)
}

pub(super) fn file_is_encrypted(path: &std::path::Path) -> Result<bool, ChatError> {
    use std::io::Read;
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() < PREFIX.len() as u64 {
        return Ok(false);
    }
    let mut prefix = [0; PREFIX.len()];
    std::fs::File::open(path)?.read_exact(&mut prefix)?;
    Ok(encrypted(&prefix))
}
