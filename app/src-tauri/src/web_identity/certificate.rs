//! Pro Installation ein privater Namensraum. Jeder Beitritt bekommt darin
//! einen eigenen Browser-Ursprung. Es gibt keinen CA-Schlüssel.

use super::Identity;
use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use std::sync::Arc;
use time::{Duration, OffsetDateTime};
use tokio_rustls::rustls::{self, ServerConfig, pki_types::PrivatePkcs8KeyDer};
use x509_parser::{extensions::GeneralName, parse_x509_certificate};
use zeroize::{Zeroize, Zeroizing};

const CREATE_ERROR: &str = "GameTunnel konnte das lokale HTTPS-Zertifikat nicht erstellen.";
const INVALID: &str = "Das lokale HTTPS-Zertifikat gehört nicht zu dieser GameTunnel-Einrichtung.";

#[cfg_attr(
    windows,
    derive(serde::Serialize, serde::Deserialize),
    serde(deny_unknown_fields)
)]
pub(super) struct Record {
    pub(super) der: Vec<u8>,
    key: Vec<u8>,
}

impl Drop for Record {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl Record {
    pub(super) fn issue() -> Result<Self, String> {
        Self::issue_at(OffsetDateTime::now_utc())
    }

    fn issue_at(now: OffsetDateTime) -> Result<Self, String> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| CREATE_ERROR)?;
        let name = format!("*.gt-{:032x}.localhost", u128::from_le_bytes(random));
        let mut params = CertificateParams::new(vec![name.clone()]).map_err(|_| CREATE_ERROR)?;
        params.distinguished_name = DistinguishedName::new();
        params
            .distinguished_name
            .push(DnType::CommonName, format!("GameTunnel {name}"));
        params.is_ca = IsCa::ExplicitNoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.not_before = now - Duration::minutes(5);
        params.not_after = now + Duration::days(180);
        let key = Zeroizing::new(KeyPair::generate().map_err(|_| CREATE_ERROR)?);
        let cert = params.self_signed(&*key).map_err(|_| CREATE_ERROR)?;
        Ok(Self {
            der: cert.der().to_vec(),
            key: key.serialize_der(),
        })
    }

    /// Auch abgelaufene Zertifikate müssen sich eindeutig zuordnen und
    /// entfernen lassen. Als Server verwenden wir sie dann nicht mehr.
    pub(super) fn into_identity(mut self) -> Result<Option<Identity>, String> {
        let (suffix, valid) = inspect(&self.der)?;
        let mut tls = ServerConfig::builder_with_provider(iroh::tls::default_provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|_| CREATE_ERROR)?
            .with_no_client_auth()
            // rustls prüft auch, ob der private Schlüssel zum Zertifikat passt.
            .with_single_cert(
                vec![std::mem::take(&mut self.der).into()],
                PrivatePkcs8KeyDer::from(std::mem::take(&mut self.key)).into(),
            )
            .map_err(|_| INVALID)?;
        tls.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(valid.then(|| Identity {
            suffix,
            tls: Arc::new(tls),
        }))
    }
}

/// Den Namensraum direkt aus dem einzigen DNS-Eintrag ablesen. Ein
/// frei konfigurierbarer Zielname wäre beim Browserstart gefährlich.
fn inspect(der: &[u8]) -> Result<(String, bool), String> {
    let (tail, cert) = parse_x509_certificate(der).map_err(|_| INVALID)?;
    let san = cert
        .subject_alternative_name()
        .ok()
        .flatten()
        .ok_or(INVALID)?;
    let [GeneralName::DNSName(name)] = san.value.general_names.as_slice() else {
        return Err(INVALID.into());
    };
    let suffix = name.strip_prefix("*.").ok_or(INVALID)?;
    let id = suffix
        .strip_prefix("gt-")
        .and_then(|s| s.strip_suffix(".localhost"))
        .ok_or(INVALID)?;
    let basic = cert.basic_constraints().ok().flatten().ok_or(INVALID)?;
    let usage = cert.key_usage().ok().flatten().ok_or(INVALID)?;
    let extended = cert
        .extended_key_usage()
        .ok()
        .flatten()
        .ok_or(INVALID)?
        .value;
    if !tail.is_empty()
        || cert.issuer() != cert.subject()
        || id.len() != 32
        || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        || basic.value.ca
        || usage.value.flags != 1
        || !extended.server_auth
        || extended.any
        || extended.client_auth
        || extended.code_signing
        || extended.email_protection
        || extended.time_stamping
        || extended.ocsp_signing
        || !extended.other.is_empty()
    {
        return Err(INVALID.into());
    }
    Ok((suffix.to_owned(), cert.validity().is_valid()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::{
        RootCertStore,
        client::{WebPkiServerVerifier, danger::ServerCertVerifier},
        pki_types::{CertificateDer, UnixTime},
    };

    #[test]
    fn trusted_leaf_covers_only_one_session_label() {
        let (identity, der) = super::super::for_test();
        let leaf = CertificateDer::from(der);
        let mut roots = RootCertStore::empty();
        roots.add(leaf.clone()).unwrap();
        let verifier = WebPkiServerVerifier::builder_with_provider(
            roots.into(),
            identity.tls.crypto_provider().clone(),
        )
        .build()
        .unwrap();
        let valid = |hostname: String| {
            verifier
                .verify_server_cert(
                    &leaf,
                    &[],
                    &hostname.try_into().unwrap(),
                    &[],
                    UnixTime::now(),
                )
                .is_ok()
        };
        assert!(valid(format!("play.{}", identity.suffix)));
        assert!(!valid(format!("two.labels.{}", identity.suffix)));
        assert!(!valid(identity.suffix));
        assert!(!valid("localhost".into()));
        assert!(!valid("example.test".into()));
    }

    #[test]
    fn private_suffix_and_key_per_installation() {
        let (first, der) = super::super::for_test();
        let (other, second_der) = super::super::for_test();
        assert_ne!(first.suffix, other.suffix);
        assert_ne!(der, second_der);
        assert!(first.suffix.starts_with("gt-"));
        assert!(first.suffix.ends_with(".localhost"));
        assert_eq!(first.tls.alpn_protocols, [b"http/1.1"]);
        let mut a = Record::issue().unwrap();
        let mut b = Record::issue().unwrap();
        std::mem::swap(&mut a.key, &mut b.key);
        assert!(a.into_identity().is_err());
    }

    #[test]
    fn expired_cert_is_identifiable_but_cannot_serve() {
        let old = Record::issue_at(OffsetDateTime::now_utc() - Duration::days(181)).unwrap();
        assert!(old.into_identity().unwrap().is_none());
    }

    #[test]
    fn unrelated_certificate_refused() {
        let key = KeyPair::generate().unwrap();
        let params = CertificateParams::new(vec!["*.example.test".into()]).unwrap();
        let cert = params.self_signed(&key).unwrap();
        assert!(inspect(cert.der()).is_err());
    }
}
