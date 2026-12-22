//! Benutzergebundener Schutz für den zufälligen lokalen Chat-Schlüssel.
use super::ChatError;
use zeroize::Zeroizing;

#[cfg(not(windows))]
pub(super) use reference::{remove, unwrap, wrap};
#[cfg(windows)]
pub(super) use windows::{remove, unwrap, wrap};

#[cfg(any(windows, target_os = "macos"))]
fn copy_key(bytes: &[u8]) -> Result<Zeroizing<[u8; 32]>, ChatError> {
    if bytes.len() != 32 {
        return Err(ChatError::DeviceKey);
    }
    let mut secret = Zeroizing::new([0; 32]);
    secret.copy_from_slice(bytes);
    Ok(secret)
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;

    // Öffentliche Zweckbindung gegen Verwechslung mit anderen DPAPI-Daten.
    const PURPOSE: &[u8] = b"gametunnel/chat/local-key/v1";
    const MAX_BLOB: usize = 16 * 1024;
    enum Operation {
        Protect,
        Unprotect,
    }

    fn input(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_ptr().cast_mut(),
        }
    }

    fn dpapi<T>(
        operation: Operation,
        bytes: &[u8],
        read: impl FnOnce(&[u8]) -> Result<T, ChatError>,
    ) -> Result<T, ChatError> {
        if bytes.is_empty() || bytes.len() > MAX_BLOB {
            return Err(ChatError::DeviceKey);
        }
        let data = input(bytes);
        let purpose = input(PURPOSE);
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: Die Eingabepuffer sind nur lesbar, begrenzt und bleiben während
        // des synchronen Aufrufs gültig. Kein Maschinenzugriff und keine Rückfragen.
        let ok = unsafe {
            match operation {
                Operation::Protect => CryptProtectData(
                    &data,
                    null(),
                    &purpose,
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                ),
                Operation::Unprotect => CryptUnprotectData(
                    &data,
                    null_mut(),
                    &purpose,
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out,
                ),
            }
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(ChatError::DeviceKey);
        }
        // SAFETY: Bei Erfolg besitzt DPAPI einen mit LocalFree freizugebenden Puffer
        // der gemeldeten Länge. Auch bei unzulässiger Schlüssellänge überschreiben.
        let buffer = unsafe { std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize) };
        let result = read(buffer);
        buffer.zeroize();
        // SAFETY: Kein Zugriff auf den Puffer nach der einmaligen Freigabe.
        unsafe { LocalFree(out.pbData.cast()) };
        result
    }

    pub fn wrap(secret: &[u8; 32], _temporary: bool) -> Result<Vec<u8>, ChatError> {
        dpapi(Operation::Protect, secret, |blob| {
            if blob.is_empty() || blob.len() > MAX_BLOB {
                return Err(ChatError::DeviceKey);
            }
            Ok(blob.to_vec())
        })
    }

    pub fn unwrap(blob: &[u8], _temporary: bool) -> Result<Zeroizing<[u8; 32]>, ChatError> {
        dpapi(Operation::Unprotect, blob, copy_key)
    }

    // Windows erzeugt keinen separaten Eintrag pro geschütztem Schlüssel.
    pub fn remove(_blob: &[u8], _temporary: bool) -> Result<(), ChatError> {
        Ok(())
    }
}

#[cfg(not(windows))]
mod reference {
    use super::*;
    use std::{
        collections::HashMap,
        sync::{Mutex, MutexGuard, OnceLock},
    };

    type Keys = HashMap<[u8; 32], Zeroizing<[u8; 32]>>;
    // Auch Integrationstests bauen den Kern als normale Abhängigkeit. Nur
    // explizite Testprofile verwenden diesen flüchtigen Schlüsselspeicher.
    fn temporary_keys() -> Result<MutexGuard<'static, Keys>, ChatError> {
        static KEYS: OnceLock<Mutex<Keys>> = OnceLock::new();
        KEYS.get_or_init(Mutex::default)
            .lock()
            .map_err(|_| ChatError::DeviceKey)
    }

    fn prefix(temporary: bool) -> &'static [u8] {
        if temporary { b"test1:" } else { b"mac1:" }
    }

    fn parse(blob: &[u8], temporary: bool) -> Result<&[u8; 32], ChatError> {
        blob.strip_prefix(prefix(temporary))
            .and_then(|id| id.try_into().ok())
            .ok_or(ChatError::DeviceKey)
    }

    pub fn wrap(secret: &[u8; 32], temporary: bool) -> Result<Vec<u8>, ChatError> {
        let mut id = [0; 32];
        getrandom::fill(&mut id).map_err(|_| ChatError::DeviceKey)?;
        if temporary {
            temporary_keys()?.insert(id, Zeroizing::new(*secret));
        } else {
            #[cfg(target_os = "macos")]
            security_framework::passwords::set_generic_password_options(secret, options(&id))
                .map_err(|_| ChatError::DeviceKey)?;
            #[cfg(not(target_os = "macos"))]
            return Err(ChatError::DeviceKey);
        }
        Ok([prefix(temporary), &id].concat())
    }

    pub fn unwrap(blob: &[u8], temporary: bool) -> Result<Zeroizing<[u8; 32]>, ChatError> {
        let id = parse(blob, temporary)?;
        if temporary {
            return temporary_keys()?
                .get(id)
                .cloned()
                .ok_or(ChatError::DeviceKey);
        }
        #[cfg(target_os = "macos")]
        {
            let bytes = security_framework::passwords::generic_password(options(id))
                .map(Zeroizing::new)
                .map_err(|_| ChatError::DeviceKey)?;
            copy_key(&bytes)
        }
        #[cfg(not(target_os = "macos"))]
        Err(ChatError::DeviceKey)
    }

    pub fn remove(blob: &[u8], temporary: bool) -> Result<(), ChatError> {
        let id = parse(blob, temporary)?;
        if temporary {
            temporary_keys()?.remove(id);
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        {
            match security_framework::passwords::delete_generic_password_options(options(id)) {
                Ok(()) => Ok(()),
                Err(error) if error.code() == -25300 => Ok(()), // errSecItemNotFound
                Err(_) => Err(ChatError::DeviceKey),
            }
        }
        #[cfg(not(target_os = "macos"))]
        Err(ChatError::DeviceKey)
    }

    #[cfg(target_os = "macos")]
    fn options(id: &[u8; 32]) -> security_framework::passwords::PasswordOptions {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        use security_framework::passwords::PasswordOptions;
        let account = URL_SAFE_NO_PAD.encode(id);
        let mut options =
            PasswordOptions::new_generic_password("io.gametunnel.desktop.chat.v1", &account);
        options.set_access_synchronized(Some(false));
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_key_survives_reopen_and_rejects_bad_data() -> Result<(), ChatError> {
        let secret = [0x51; 32];
        let blob = wrap(&secret, true)?;
        assert_ne!(blob, secret);
        assert_eq!(*unwrap(&blob, true)?, secret);
        assert_eq!(*unwrap(&blob, true)?, secret);
        assert!(unwrap(&[], true).is_err());
        assert!(unwrap(&blob[..blob.len() - 1], true).is_err());
        let mut modified = blob.clone();
        modified[0] ^= 1;
        assert!(unwrap(&modified, true).is_err());
        remove(&blob, true)?;
        Ok(())
    }

    #[cfg(not(windows))]
    #[test]
    fn temporary_keys_are_isolated_and_never_accepted_as_real_items() -> Result<(), ChatError> {
        let first = wrap(&[11; 32], true)?;
        let second = wrap(&[12; 32], true)?;
        assert_ne!(first, second);
        assert!(unwrap(&first, false).is_err());
        remove(&first, true)?;
        assert!(unwrap(&first, true).is_err());
        assert_eq!(*unwrap(&second, true)?, [12; 32]);
        remove(&second, true)?;
        Ok(())
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    #[test]
    fn no_plaintext_fallback_without_native_keystore() {
        assert!(wrap(&[11; 32], false).is_err());
        assert!(unwrap(&[11; 32], false).is_err());
    }
}
