//! Nur der angemeldete Windows-Benutzer darf den lokalen Schlüssel mit
//! DPAPI wieder lesen. In den Zertifikatspeicher kommt nur der öffentliche Teil.

mod store;

use super::{HttpsStatus, Identity, certificate::Record};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

const FILE: &str = "browser-https.dpapi";
const MAX_FILE: u64 = 32 * 1024;
const READ: &str =
    "Das lokale HTTPS-Zertifikat konnte mit diesem Windows-Konto nicht gelesen werden.";
const SAVE: &str = "GameTunnel konnte den lokalen HTTPS-Schlüssel nicht sicher speichern.";

pub fn status(dir: &Path) -> Result<HttpsStatus, String> {
    if !dir.join(FILE).try_exists().map_err(|_| READ)? {
        return Ok(HttpsStatus::Missing);
    }
    // Abgelaufene Zertifikate müssen sich weiterhin entfernen lassen.
    Ok(if ready(dir)?.is_some() {
        HttpsStatus::Ready
    } else {
        HttpsStatus::Renew
    })
}

pub fn load(dir: &Path) -> Result<Identity, String> {
    ready(dir)?.ok_or_else(|| "Richte lokales HTTPS zum Mitspielen zuerst ein.".into())
}

fn ready(dir: &Path) -> Result<Option<Identity>, String> {
    let Some(record) = read(dir)? else {
        return Ok(None);
    };
    let der = record.der.clone();
    let identity = record.into_identity()?;
    if identity.is_some() && store::trusted(&der)? {
        return Ok(identity);
    }
    Ok(None)
}

pub fn install(dir: &Path) -> Result<(), String> {
    if ready(dir)?.is_some() {
        return Ok(());
    }
    // Erneuerung nur auf ausdrücklichen Wunsch. Insbesondere niemals ein
    // Zertifikat von der Festplatte als vertrauenswürdig importieren.
    remove(dir)?;
    let record = Record::issue()?;
    // Erst die Zuordnung sichern, damit auch nach einem Absturz während
    // der Windows-Abfrage das exakte Zertifikat entfernt werden kann.
    save(dir, &record)?;
    if let Err(message) = store::add(&record.der) {
        // Abgebrochene Einrichtung. Es gibt keinen neuen Vertrauenseintrag.
        let _ = fs::remove_file(dir.join(FILE));
        return Err(message);
    }
    match store::trusted(&record.der) {
        Ok(true) => Ok(()),
        result => {
            // Nur wenn auch das Entfernen gelingt, die Zuordnung löschen.
            remove(dir)?;
            Err(result.err().unwrap_or_else(|| store::TRUST_ERROR.into()))
        }
    }
}

pub fn remove(dir: &Path) -> Result<(), String> {
    let Some(record) = read(dir)? else {
        return Ok(());
    };
    let der = record.der.clone();
    // Vor dem Entfernen auch bei Ablauf Namen und Schlüsselzuordnung prüfen.
    record.into_identity()?;
    store::remove(&der)?;
    fs::remove_file(dir.join(FILE))
        .map_err(|_| "Der lokale HTTPS-Schlüssel konnte nicht gelöscht werden.".into())
}

fn read(dir: &Path) -> Result<Option<Record>, String> {
    let file = match File::open(dir.join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(READ.into()),
    };
    let mut blob = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut blob)
        .map_err(|_| READ)?;
    if blob.is_empty() || blob.len() as u64 > MAX_FILE {
        return Err(READ.into());
    }
    let data = dpapi(&mut blob, Operation::Decrypt)?;
    serde_json::from_slice(&data)
        .map(Some)
        .map_err(|_| READ.into())
}

fn save(dir: &Path, record: &Record) -> Result<(), String> {
    let mut data = Zeroizing::new(Vec::with_capacity(4096));
    serde_json::to_writer(&mut *data, record).map_err(|_| SAVE)?;
    let protected = dpapi(&mut data, Operation::Encrypt)?;
    fs::create_dir_all(dir).map_err(|_| SAVE)?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| SAVE)?;
    file.write_all(&protected).map_err(|_| SAVE)?;
    file.as_file().sync_all().map_err(|_| SAVE)?;
    file.persist_noclobber(dir.join(FILE)).map_err(|_| SAVE)?;
    Ok(())
}

enum Operation {
    Encrypt,
    Decrypt,
}

fn dpapi(data: &mut [u8], operation: Operation) -> Result<Zeroizing<Vec<u8>>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().map_err(|_| READ)?,
        pbData: data.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Eingabe und Ausgabe leben bis zum Ende des synchronen Aufrufs.
    // Ohne LOCAL_MACHINE bleibt der Schutz auf das Windows-Konto beschränkt.
    let (ok, error) = unsafe {
        match operation {
            Operation::Encrypt => (
                CryptProtectData(
                    &input,
                    null(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                ),
                SAVE,
            ),
            Operation::Decrypt => (
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                ),
                READ,
            ),
        }
    };
    if ok == 0 || output.pbData.is_null() {
        return Err(error.into());
    }
    // SAFETY: DPAPI liefert genau cbData Bytes und überträgt den Speicher
    // dem Aufrufer. Vor LocalFree auch die Windows-Kopie überschreiben.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trip_without_changing_trust() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(status(dir.path()).unwrap(), HttpsStatus::Missing);
        let record = Record::issue().unwrap();
        save(dir.path(), &record).unwrap();
        assert!(save(dir.path(), &record).is_err());
        let restored = read(dir.path()).unwrap().unwrap();
        assert_eq!(restored.der, record.der);
        assert!(restored.into_identity().unwrap().is_some());
        fs::write(dir.path().join(FILE), b"invalid").unwrap();
        assert!(read(dir.path()).is_err());
    }
}
