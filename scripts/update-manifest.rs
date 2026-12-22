//! Prüft beide Installer und schreibt erst dann das statische Tauri-Update-Manifest.

use std::path::Path;
use std::{env, fs};

use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DOWNLOADS: &str = "https://github.com/iannikde/gametunnel/releases/download";

fn decode(encoded: &str) -> Result<String> {
    Ok(String::from_utf8(STANDARD.decode(encoded.trim())?)?)
}

fn verify(key: &PublicKey, data: &[u8], encoded: &str, version: &str) -> Result<()> {
    let signature = Signature::decode(&decode(encoded)?)?;
    key.verify(data, &signature, false)?;
    // Wie im Updater erst nach der Signaturprüfung die gebundene Version lesen.
    let signed = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"));
    if signed != Some(version) {
        return Err("Die Signatur gehört nicht zu dieser Release-Version".into());
    }
    Ok(())
}

fn manifest(dir: &Path, key: &PublicKey, version: &str, notes: &str) -> Result<Value> {
    let platform = |suffix: &str| -> Result<Value> {
        let name = format!("GameTunnel_{version}_x64{suffix}");
        let data = fs::read(dir.join(&name))?;
        let signature = fs::read_to_string(dir.join(format!("{name}.sig")))?;
        verify(key, &data, &signature, version)?;
        Ok(json!({
            "url": format!("{DOWNLOADS}/v{version}/{name}"),
            "signature": signature.trim(),
        }))
    };
    Ok(json!({
        "version": version,
        "notes": notes.trim(),
        "platforms": {
            "windows-x86_64-nsis": platform("-setup.exe")?,
            "windows-x86_64-msi": platform("_en-US.msi")?,
        }
    }))
}

fn release_version(version: &str) -> bool {
    let number = |value: &str| {
        !value.is_empty()
            && (value == "0" || !value.starts_with('0'))
            && value.bytes().all(|b| b.is_ascii_digit())
            && value.parse::<u32>().is_ok()
    };
    let base = match version.split_once("-experimental.") {
        Some((base, counter)) if number(counter) && counter != "0" => base,
        Some(_) => return false,
        None => version,
    };
    base.split('.').count() == 3 && base.split('.').all(number)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [directory, notes] = &args[..] else {
        return Err("Aufruf mit Download-Ordner und Release-Notizen".into());
    };
    let tag = env::var("GITHUB_REF_NAME")?;
    let version = tag.strip_prefix('v').ok_or("Ungültiger Release-Tag")?;
    if !release_version(version) {
        return Err("Ungültige Versionsnummer".into());
    }
    let key = PublicKey::decode(&decode(&env::var("GAMETUNNEL_UPDATER_PUBLIC_KEY")?)?)?;
    let dir = Path::new(directory);
    let update = manifest(dir, &key, version, &fs::read_to_string(notes)?)?;
    fs::write(
        dir.join("latest.json"),
        serde_json::to_string_pretty(&update)?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Öffentlicher Testvektor aus tauri-plugin-updater 2.14.1 (src/updater.rs).
    // Tauri-CLI mit --app-version 2.0.0, Inhalt exakt die vier Bytes „test“.
    const KEY: &str = "untrusted comment: minisign public key: A49EF4746FA6E6D7\n\
        RWTX5qZvdPSepDGWg2bz8n6ArQnBMwgQK1geVosorcbLzcunD+KJ+cYe";
    const SIGNATURE: &str = "untrusted comment: signature from tauri secret key\n\
        RUTX5qZvdPSepPF2zsjvP/L/TQtBLRnWRvaq+4omK1UEugtQp/USrGiI1v762sDy3id3aor7bRC9ETyeot6lMHHrWoZ5hjUM1Qc=\n\
        trusted comment: timestamp:1791649051\tfile:payload\tversion:2.0.0\n\
        DDq2CLOEl5cQmC2eJRHlnZPVViOZsu1CjpPKQoei4A/XBfkDqGO0B+QMrcrHgEQ5qV3mne75tdFWhJpqUXh9AA==";

    #[test]
    fn only_stable_and_numbered_experimental_tags_are_published() {
        for version in ["0.3.0", "0.3.1-experimental.1", "1.0.0-experimental.10"] {
            assert!(release_version(version));
        }
        for version in [
            "0.3.1-experimental",
            "0.3.1-experimental.0",
            "0.3.1-experimental.01",
            "0.3.1-beta.1",
            "0.3.1-experimental.2+local",
            "0.03.1",
            "0.3",
            "0.3.1/other",
        ] {
            assert!(!release_version(version));
        }
    }

    #[test]
    fn checks_installer_and_signed_version() {
        let key = PublicKey::decode(KEY).unwrap();
        let sig = STANDARD.encode(SIGNATURE);
        verify(&key, b"test", &sig, "2.0.0").unwrap();
        assert!(verify(&key, b"edited", &sig, "2.0.0").is_err());
        assert!(verify(&key, b"test", &sig, "2.1.0").is_err());
        let altered = STANDARD.encode(SIGNATURE.replace("2.0.0", "2.1.0"));
        assert!(verify(&key, b"test", &altered, "2.1.0").is_err());
        let other = PublicKey::decode(&KEY.replace("DGW", "DBW")).unwrap();
        assert!(verify(&other, b"test", &sig, "2.0.0").is_err());
    }

    #[test]
    fn publishes_both_installers_only_after_verification() -> Result<()> {
        let dir = env::temp_dir().join(format!("update-test-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let key = PublicKey::decode(KEY)?;
        let signature = STANDARD.encode(SIGNATURE);
        let exe = "GameTunnel_2.0.0_x64-setup.exe";
        let msi = "GameTunnel_2.0.0_x64_en-US.msi";
        for name in [exe, msi] {
            fs::write(dir.join(name), b"test")?;
            fs::write(dir.join(format!("{name}.sig")), &signature)?;
        }
        let result = manifest(&dir, &key, "2.0.0", "Neu")?;
        assert_eq!(result["version"], "2.0.0");
        assert_eq!(result["notes"], "Neu");
        for (target, name) in [("windows-x86_64-nsis", exe), ("windows-x86_64-msi", msi)] {
            let entry = &result["platforms"][target];
            assert_eq!(entry["signature"], signature);
            assert_eq!(entry["url"], format!("{DOWNLOADS}/v2.0.0/{name}"));
        }
        fs::write(dir.join(msi), b"edited")?;
        assert!(manifest(&dir, &key, "2.0.0", "Neu").is_err());
        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
