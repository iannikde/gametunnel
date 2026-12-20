//! Einladungen: Link und Text zum Weitergeben, Host-ID aus beliebigem Text.
//!
//! Der Link enthält nur die ID, nie das Passwort. Das gibt der Host getrennt
//! weiter.

use std::str::FromStr;

use iroh::EndpointId;

/// URL-Schema, das die App beim Installieren unter Windows registriert.
pub const SCHEME: &str = "gametunnel";

/// Länge einer Endpoint-ID in Hex-Schreibweise.
const HEX_ID_LEN: usize = 64;

/// `gametunnel://join/<ID>`
pub fn invite_link(id: &EndpointId) -> String {
    format!("{SCHEME}://join/{id}")
}

/// Text zum Einfügen in einen Chat.
pub fn invite_text(host_name: &str, id: &EndpointId) -> String {
    format!(
        "{host_name} lädt dich zum Spielen ein.\n\
         {link}\n\
         Öffne den Link oder füge diese Nachricht in GameTunnel unter „Mitspielen“ ein. \
         Das Passwort bekommst du separat.",
        link = invite_link(id),
    )
}

/// Findet eine Host-ID in eingefügtem Text: nur die ID, der Link oder der
/// ganze Einladungstext.
pub fn parse_host_id(text: &str) -> Option<EndpointId> {
    let text = text.trim();
    if let Ok(id) = EndpointId::from_str(text) {
        return Some(id);
    }
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() == HEX_ID_LEN && t.chars().all(|c| c.is_ascii_hexdigit()))
        .find_map(|t| EndpointId::from_str(t).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    fn id() -> EndpointId {
        SecretKey::generate().public()
    }

    #[test]
    fn reads_plain_id() {
        let id = id();
        assert_eq!(parse_host_id(&format!("  {id}\n")), Some(id));
    }

    #[test]
    fn reads_link() {
        let id = id();
        assert_eq!(parse_host_id(&invite_link(&id)), Some(id));
    }

    #[test]
    fn reads_whole_invite_text() {
        let id = id();
        assert_eq!(parse_host_id(&invite_text("Alex", &id)), Some(id));
        let legacy = format!(
            "Alex lädt dich zu GameTunnel ein.\nLink: gametunnel://join/{id}\nOder in GameTunnel unter „Mitspielen“ diese ID eingeben: {id}"
        );
        assert_eq!(parse_host_id(&legacy), Some(id));
    }

    #[test]
    fn rejects_text_without_id() {
        assert_eq!(parse_host_id("hallo"), None);
        assert_eq!(parse_host_id(""), None);
        assert_eq!(parse_host_id(&"g".repeat(64)), None);
    }

    #[test]
    fn invite_never_contains_more_than_the_id() {
        let id = id();
        let text = invite_text("Alex", &id);
        assert_eq!(text.matches(&id.to_string()).count(), 1);
        assert!(!text.to_lowercase().contains("passwort:"));
    }
}
