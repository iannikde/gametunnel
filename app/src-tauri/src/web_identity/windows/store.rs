//! Nur den physischen ROOT-Speicher des aktuellen Benutzers öffnen.
//! Der logische Sammelspeicher enthält auch Zertifikate des Computers.

use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{CRYPT_E_NOT_FOUND, GetLastError},
        Security::Cryptography::{
            CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL, CERT_CHAIN_DISABLE_AUTH_ROOT_AUTO_UPDATE,
            CERT_CHAIN_PARA, CERT_CONTEXT, CERT_STORE_ADD_NEW, CERT_STORE_PROV_SYSTEM_REGISTRY_W,
            CERT_STORE_READONLY_FLAG, CERT_SYSTEM_STORE_CURRENT_USER, CERT_TRUST_NO_ERROR,
            CERT_USAGE_MATCH, CTL_USAGE, CertAddEncodedCertificateToStore, CertCloseStore,
            CertDeleteCertificateFromStore, CertEnumCertificatesInStore, CertFreeCertificateChain,
            CertFreeCertificateContext, CertGetCertificateChain, CertOpenStore, HCERTSTORE,
            USAGE_MATCH_TYPE_AND, X509_ASN_ENCODING, szOID_PKIX_KP_SERVER_AUTH,
        },
    },
    core::w,
};

const STORE_ERROR: &str = "Der persönliche Zertifikatspeicher von Windows ist nicht verfügbar.";
pub(super) const TRUST_ERROR: &str = "Windows vertraut dem lokalen HTTPS-Zertifikat nicht. Prüfe die Zertifikate deines Windows-Kontos.";

pub(super) fn add(der: &[u8]) -> Result<(), String> {
    Store::open(0)?.add(der)
}

pub(super) fn remove(der: &[u8]) -> Result<(), String> {
    Store::open(0)?.remove(der)
}

pub(super) fn trusted(der: &[u8]) -> Result<bool, String> {
    let store = Store::open(CERT_STORE_READONLY_FLAG)?;
    let Some(context) = store.find(der)? else {
        return Ok(false);
    };
    // SAFETY: find hat genau eine gültige Referenz zurückgegeben.
    let result = check_chain(unsafe { &*context });
    // SAFETY: Die Prüfung ist beendet und die Referenz wird nicht mehr benötigt.
    unsafe { CertFreeCertificateContext(context) };
    result
}

struct Store(HCERTSTORE);

impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: Der einzige Besitzer schließt das gültige Handle genau einmal.
        unsafe { CertCloseStore(self.0, 0) };
    }
}

impl Store {
    fn open(flags: u32) -> Result<Self, String> {
        // SAFETY: ROOT ist eine statische, nullterminierte UTF-16-Zeichenfolge.
        let store = unsafe {
            CertOpenStore(
                CERT_STORE_PROV_SYSTEM_REGISTRY_W,
                0,
                0,
                CERT_SYSTEM_STORE_CURRENT_USER | flags,
                w!("ROOT").cast(),
            )
        };
        if store.is_null() {
            return Err(STORE_ERROR.into());
        }
        Ok(Self(store))
    }

    fn add(&self, der: &[u8]) -> Result<(), String> {
        // SAFETY: Der Puffer bleibt gültig. Windows kopiert nur die öffentlichen
        // DER-Daten. ADD_NEW darf keinen vorhandenen Eintrag ersetzen.
        let ok = unsafe {
            CertAddEncodedCertificateToStore(
                self.0,
                X509_ASN_ENCODING,
                der.as_ptr(),
                der.len() as u32,
                CERT_STORE_ADD_NEW,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(
                "Windows hat die Einrichtung des lokalen HTTPS-Zertifikats nicht bestätigt.".into(),
            );
        }
        Ok(())
    }

    fn remove(&self, der: &[u8]) -> Result<(), String> {
        if let Some(context) = self.find(der)? {
            // SAFETY: Delete verbraucht die Referenz auch bei einem Fehler.
            if unsafe { CertDeleteCertificateFromStore(context) } == 0 {
                return Err("Windows konnte das lokale HTTPS-Zertifikat nicht entfernen.".into());
            }
        }
        Ok(())
    }

    fn find(&self, der: &[u8]) -> Result<Option<*const CERT_CONTEXT>, String> {
        let mut current = null();
        loop {
            // SAFETY: Enum gibt die vorherige Referenz frei. Der neue Kontext
            // und sein DER-Puffer gelten bis zur nächsten Freigabe.
            current = unsafe { CertEnumCertificatesInStore(self.0, current) };
            if current.is_null() {
                // SAFETY: Der letzte Aufruf auf diesem Thread war Enum.
                return if unsafe { GetLastError() } == CRYPT_E_NOT_FOUND as u32 {
                    Ok(None)
                } else {
                    Err(STORE_ERROR.into())
                };
            }
            // SAFETY: Der Kontext ist gültig und die Länge kommt aus demselben Eintrag.
            let encoded = unsafe {
                std::slice::from_raw_parts(
                    (*current).pbCertEncoded,
                    (*current).cbCertEncoded as usize,
                )
            };
            if encoded == der {
                return Ok(Some(current));
            }
        }
    }
}

/// Ein Eintrag allein genügt nicht. Windows kann das Zertifikat z. B.
/// durch eine Richtlinie für Server sperren. Die Prüfung bleibt lokal.
fn check_chain(context: &CERT_CONTEXT) -> Result<bool, String> {
    let mut usage = szOID_PKIX_KP_SERVER_AUTH.cast_mut();
    let params = CERT_CHAIN_PARA {
        cbSize: size_of::<CERT_CHAIN_PARA>() as u32,
        RequestedUsage: CERT_USAGE_MATCH {
            dwType: USAGE_MATCH_TYPE_AND,
            Usage: CTL_USAGE {
                cUsageIdentifier: 1,
                rgpszUsageIdentifier: &mut usage,
            },
        },
        ..Default::default()
    };
    let mut chain = null_mut();
    // SAFETY: Der Zertifikatkontext bleibt während der Prüfung gültig.
    // Die Eingaben werden nur während des synchronen Aufrufs gelesen.
    unsafe {
        if CertGetCertificateChain(
            null_mut(),
            context,
            null(),
            null_mut(),
            &params,
            CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL | CERT_CHAIN_DISABLE_AUTH_ROOT_AUTO_UPDATE,
            null(),
            &mut chain,
        ) == 0
        {
            return Err(STORE_ERROR.into());
        }
        let trusted = (*chain).TrustStatus.dwErrorStatus == CERT_TRUST_NO_ERROR;
        CertFreeCertificateChain(chain);
        Ok(trusted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::Cryptography::CERT_STORE_PROV_MEMORY;

    #[test]
    fn removes_only_exact_der_in_memory() {
        // SAFETY: Leerer, flüchtiger Speicher ohne Verbindung zum Benutzerkonto.
        let handle = unsafe { CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, null()) };
        assert!(!handle.is_null());
        let store = Store(handle);
        let (_, own) = crate::web_identity::for_test();
        let (_, other) = crate::web_identity::for_test();
        store.add(&own).unwrap();
        store.add(&other).unwrap();
        store.remove(&own).unwrap();
        assert!(store.find(&own).unwrap().is_none());
        assert!(store.add(&other).is_err());
        store.remove(&other).unwrap();
        assert!(store.find(&other).unwrap().is_none());
    }
}
