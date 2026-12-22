//! Die lokale Datei ist authentifiziert und an die Gegenstelle gebunden.
use base64::{Engine, engine::general_purpose::STANDARD};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use iroh::EndpointId;
use zeroize::Zeroizing;

use super::ChatError;

const PREFIX: &[u8] = b"GTCHAT2:";
const NONCE: usize = 24;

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
    pub fn from_secret(secret: &[u8; 32]) -> Self {
        Self(XChaCha20Poly1305::new(secret.into()))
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
