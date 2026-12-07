use zeroize::Zeroizing;

#[cfg(windows)]
mod platform {
    use keyring_core::{api::CredentialStoreApi, Entry, Error};
    use std::{collections::HashMap, sync::Mutex};
    use windows_native_keyring_store::Store;

    // Read/replace/delete must not race on the same WinCred target.
    static ACCESS: Mutex<()> = Mutex::new(());
    const UNAVAILABLE: &str = "Windows Credential Manager unavailable.";

    fn with_entry<T>(
        operation: impl FnOnce(Entry) -> keyring_core::Result<T>,
    ) -> Result<T, String> {
        let _access = ACCESS.lock().map_err(|_| UNAVAILABLE)?;
        let options = HashMap::from([("target", "FlowType/xAI"), ("persistence", "Local")]);
        let entry = Store::new()
            .and_then(|store| store.build("FlowType", "xAI", Some(&options)))
            .map_err(|_| UNAVAILABLE)?;
        operation(entry).map_err(|err| match err {
            Error::NoEntry => "No xAI key saved in Windows Credential Manager.".into(),
            _ => UNAVAILABLE.into(),
        })
    }

    pub(super) fn save(key: &str) -> Result<(), String> {
        with_entry(|entry| entry.set_password(key))
    }

    pub(super) fn load() -> Result<String, String> {
        with_entry(|entry| entry.get_password())
    }

    pub(super) fn delete() -> Result<(), String> {
        with_entry(|entry| match entry.delete_credential() {
            Err(Error::NoEntry) => Ok(()),
            other => other,
        })
    }
}

#[cfg(not(windows))]
mod platform {
    const UNSUPPORTED: &str = "xAI key storage requires Windows Credential Manager.";

    pub(super) fn save(_: &str) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
    pub(super) fn load() -> Result<String, String> {
        Err(UNSUPPORTED.into())
    }
    pub(super) fn delete() -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
}

fn validate(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > 1024 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        Err("Invalid xAI key: expected a single nonempty ASCII token.".into())
    } else {
        Ok(())
    }
}

/// Store or replace the current Windows user's key. No network request is made.
pub fn save_key(key: &str) -> Result<(), String> {
    let key = key.trim();
    validate(key)?;
    platform::save(key)
}

/// Remove the stored key. A missing credential is already deleted.
pub fn delete_key() -> Result<(), String> {
    platform::delete()
}

pub(super) fn load_key() -> Result<Zeroizing<String>, String> {
    let key = Zeroizing::new(platform::load()?);
    validate(&key)?;
    Ok(key)
}
