//! Anmeldung per Passwort mit SPAKE2.
//!
//! Das Passwort verlässt den Rechner nie. Beide Seiten leiten daraus mit
//! Argon2id einen Schlüssel ab (Salz: die Host-ID), führen damit SPAKE2 aus
//! und bestätigen sich gegenseitig per HMAC über den gemeinsamen Schlüssel.
//! Wer das falsche Passwort hat, erfährt nur „falsch“, nicht mehr. Jeder
//! Versuch prüft genau ein Passwort, Raten offline geht nicht.
//!
//! Beide Endpoint-IDs fließen als Identitäten in SPAKE2 ein. iroh hat sie
//! beim Verbindungsaufbau schon per TLS geprüft.

use hmac::{Hmac, Mac};
use iroh::EndpointId;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};
use thiserror::Error;
use zeroize::Zeroize;

type HmacSha256 = Hmac<Sha256>;

const FRIEND_CONFIRM: &[u8] = b"gametunnel/1 friend confirm";
const HOST_CONFIRM: &[u8] = b"gametunnel/1 host confirm";

/// Aus dem Passwort abgeleiteter Schlüssel. Der Host speichert nur ihn,
/// nie das Passwort selbst.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordKey(#[serde(with = "hex32")] pub [u8; 32]);

impl Drop for PasswordKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl std::fmt::Debug for PasswordKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PasswordKey(…)")
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AuthError {
    #[error("Passwort ist leer")]
    EmptyPassword,
    #[error("Passwort-Ableitung fehlgeschlagen")]
    Derivation,
    #[error("ungültige Nachricht der Gegenseite")]
    BadMessage,
    #[error("Passwort falsch")]
    WrongPassword,
}

/// Leitet den Passwortschlüssel für einen Host ab (Argon2id, Standardwerte).
pub fn derive_password_key(host_id: &EndpointId, password: &str) -> Result<PasswordKey, AuthError> {
    let password = password.trim();
    if password.is_empty() {
        return Err(AuthError::EmptyPassword);
    }
    let mut salt = b"gametunnel/1 ".to_vec();
    salt.extend_from_slice(host_id.as_bytes());
    let mut out = [0u8; 32];
    argon2::Argon2::default()
        .hash_password_into(password.as_bytes(), &salt, &mut out)
        .map_err(|_| AuthError::Derivation)?;
    Ok(PasswordKey(out))
}

fn identities(friend: &EndpointId, host: &EndpointId) -> (Identity, Identity) {
    (
        Identity::new(friend.as_bytes()),
        Identity::new(host.as_bytes()),
    )
}

fn mac(shared: &[u8], label: &[u8]) -> Vec<u8> {
    let mut m =
        <HmacSha256 as Mac>::new_from_slice(shared).expect("HMAC nimmt jede Schlüssellänge");
    m.update(label);
    m.finalize().into_bytes().to_vec()
}

fn verify(shared: &[u8], label: &[u8], tag: &[u8]) -> bool {
    let mut m =
        <HmacSha256 as Mac>::new_from_slice(shared).expect("HMAC nimmt jede Schlüssellänge");
    m.update(label);
    m.verify_slice(tag).is_ok()
}

/// Freundes-Seite der Anmeldung.
pub struct FriendAuth {
    state: Spake2<Ed25519Group>,
}

impl FriendAuth {
    /// Startet die Anmeldung. Die Nachricht geht im `Hello` an den Host.
    pub fn start(key: &PasswordKey, friend: &EndpointId, host: &EndpointId) -> (Self, Vec<u8>) {
        let (a, b) = identities(friend, host);
        let (state, msg) = Spake2::<Ed25519Group>::start_a(&Password::new(key.0), &a, &b);
        (Self { state }, msg)
    }

    /// Verarbeitet die Antwort des Hosts. Gibt die eigene Bestätigung und den
    /// Prüfer für die Bestätigung des Hosts zurück.
    pub fn finish(self, host_msg: &[u8]) -> Result<(Vec<u8>, HostConfirmCheck), AuthError> {
        let shared = self
            .state
            .finish(host_msg)
            .map_err(|_| AuthError::BadMessage)?;
        Ok((mac(&shared, FRIEND_CONFIRM), HostConfirmCheck { shared }))
    }
}

/// Prüft beim Freund, dass auch der Host das Passwort kennt.
pub struct HostConfirmCheck {
    shared: Vec<u8>,
}

impl HostConfirmCheck {
    pub fn verify(&self, host_confirm: &[u8]) -> Result<(), AuthError> {
        if verify(&self.shared, HOST_CONFIRM, host_confirm) {
            Ok(())
        } else {
            Err(AuthError::WrongPassword)
        }
    }
}

/// Host-Seite der Anmeldung.
pub struct HostAuth {
    shared: Vec<u8>,
}

impl HostAuth {
    /// Antwortet auf die Nachricht des Freundes. Die Antwort geht als
    /// `Challenge` zurück.
    pub fn respond(
        key: &PasswordKey,
        friend: &EndpointId,
        host: &EndpointId,
        friend_msg: &[u8],
    ) -> Result<(Self, Vec<u8>), AuthError> {
        let (a, b) = identities(friend, host);
        let (state, msg) = Spake2::<Ed25519Group>::start_b(&Password::new(key.0), &a, &b);
        let shared = state
            .finish(friend_msg)
            .map_err(|_| AuthError::BadMessage)?;
        Ok((Self { shared }, msg))
    }

    /// Prüft die Bestätigung des Freundes. Bei Erfolg kommt die eigene
    /// Bestätigung für den Freund zurück.
    pub fn verify_friend(&self, friend_confirm: &[u8]) -> Result<Vec<u8>, AuthError> {
        if verify(&self.shared, FRIEND_CONFIRM, friend_confirm) {
            Ok(mac(&self.shared, HOST_CONFIRM))
        } else {
            Err(AuthError::WrongPassword)
        }
    }
}

mod hex32 {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        s.serialize_str(&hex)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let hex = String::deserialize(d)?;
        if hex.len() != 64 {
            return Err(D::Error::custom("erwartet 64 Hex-Zeichen"));
        }
        let mut out = [0u8; 32];
        for (i, chunk) in hex.as_bytes().chunks(2).enumerate() {
            let s = std::str::from_utf8(chunk).map_err(D::Error::custom)?;
            out[i] = u8::from_str_radix(s, 16).map_err(D::Error::custom)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    fn ids() -> (EndpointId, EndpointId) {
        (
            SecretKey::generate().public(),
            SecretKey::generate().public(),
        )
    }

    /// Spielt die ganze Anmeldung durch und gibt das Ergebnis beim Host zurück.
    fn run(friend_pw: &str, host_pw: &str) -> Result<(), AuthError> {
        let (friend, host) = ids();
        let friend_key = derive_password_key(&host, friend_pw).unwrap();
        let host_key = derive_password_key(&host, host_pw).unwrap();
        let (fa, hello) = FriendAuth::start(&friend_key, &friend, &host);
        let (ha, challenge) = HostAuth::respond(&host_key, &friend, &host, &hello)?;
        let (confirm, check) = fa.finish(&challenge)?;
        let host_confirm = ha.verify_friend(&confirm)?;
        check.verify(&host_confirm)
    }

    #[test]
    fn same_password_succeeds_both_ways() {
        assert_eq!(run("Gras-Tisch 42", "Gras-Tisch 42"), Ok(()));
    }

    #[test]
    fn wrong_password_fails_at_host() {
        assert_eq!(run("falsch", "richtig"), Err(AuthError::WrongPassword));
    }

    #[test]
    fn password_is_trimmed() {
        assert_eq!(run("  geheim ", "geheim"), Ok(()));
    }

    #[test]
    fn empty_password_is_rejected() {
        let (_, host) = ids();
        assert_eq!(
            derive_password_key(&host, "   "),
            Err(AuthError::EmptyPassword)
        );
    }

    #[test]
    fn key_depends_on_host_id() {
        let (a, b) = ids();
        assert_ne!(
            derive_password_key(&a, "geheim").unwrap(),
            derive_password_key(&b, "geheim").unwrap()
        );
    }

    #[test]
    fn forged_host_confirm_is_rejected() {
        let (friend, host) = ids();
        let key = derive_password_key(&host, "geheim").unwrap();
        let (fa, hello) = FriendAuth::start(&key, &friend, &host);
        let (_ha, challenge) = HostAuth::respond(&key, &friend, &host, &hello).unwrap();
        let (_confirm, check) = fa.finish(&challenge).unwrap();
        assert_eq!(check.verify(&[0u8; 32]), Err(AuthError::WrongPassword));
    }

    #[test]
    fn garbage_message_is_rejected() {
        let (friend, host) = ids();
        let key = derive_password_key(&host, "geheim").unwrap();
        assert!(matches!(
            HostAuth::respond(&key, &friend, &host, b"kaputt"),
            Err(AuthError::BadMessage)
        ));
    }

    #[test]
    fn password_key_serializes_as_hex() {
        #[derive(Serialize, Deserialize)]
        struct W {
            k: PasswordKey,
        }
        let w = W {
            k: PasswordKey([0xab; 32]),
        };
        let text = toml::to_string(&w).unwrap();
        assert!(text.contains(&"ab".repeat(32)));
        let back: W = toml::from_str(&text).unwrap();
        assert_eq!(back.k, w.k);
        assert_eq!(format!("{:?}", w.k), "PasswordKey(…)");
    }
}
