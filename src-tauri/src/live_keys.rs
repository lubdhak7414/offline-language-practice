//! Where Live conversation API keys are kept.
//!
//! A key lives in the operating system's keychain (macOS Keychain, Windows
//! Credential Manager, Secret Service on Linux) or, when none is usable, in
//! memory for this run only. It is never written to SQLite, `app_settings`,
//! a backup, the diagnostics report or a log, and nothing here prints one.
//! There is deliberately no plaintext-file fallback (guide section 5, item
//! 9): the learner is told the key is session-only and enters it again.
//!
//! The store is behind a trait so command tests use [`MemoryStore`] and never
//! touch the real keychain. [`KeyringStore`] does no I/O until it is used:
//! constructing it at startup reads nothing.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::live::{ApiKey, LiveProvider};

/// Keychain service name; the account is the provider's `as_str()`.
pub const KEYRING_SERVICE: &str = "com.offline.practice.live";

/// Where a provider's key currently is. Serialized as the `LiveStorage`
/// string in the IPC contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyStorage {
    Keychain,
    Session,
    None,
}

/// Failures carry a fixed, short message and never any key text.
pub type KeyResult<T> = Result<T, String>;

pub trait KeyStore: Send + Sync {
    /// Whether the keychain is usable right now. Reads no key.
    fn available(&self) -> bool;
    /// Where the key is, without reading it.
    fn storage(&self, p: LiveProvider) -> KeyResult<KeyStorage>;
    /// The key itself. Only a started session may call this.
    fn get(&self, p: LiveProvider) -> KeyResult<Option<ApiKey>>;
    /// Save, reporting where it went.
    fn set(&self, p: LiveProvider, key: &ApiKey) -> KeyResult<KeyStorage>;
    /// Remove from every place it may be. Removing nothing is fine.
    fn clear(&self, p: LiveProvider) -> KeyResult<()>;
}

/// Session-only keys (and the test fake). Held in memory, gone at exit.
pub struct MemoryStore {
    keys: Mutex<HashMap<&'static str, String>>,
    /// What this store claims to be. `Session` for the real fallback;
    /// `Keychain` lets tests stand in for a working keychain.
    claims: KeyStorage,
}

impl MemoryStore {
    /// Session-only: no keychain is available.
    pub fn new() -> Self {
        MemoryStore {
            keys: Mutex::new(HashMap::new()),
            claims: KeyStorage::Session,
        }
    }

    /// A fake that behaves like a working keychain, for tests.
    #[cfg(test)]
    pub fn pretending_to_be_a_keychain() -> Self {
        MemoryStore {
            claims: KeyStorage::Keychain,
            ..MemoryStore::new()
        }
    }

    fn map(&self) -> std::sync::MutexGuard<'_, HashMap<&'static str, String>> {
        self.keys.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Default for MemoryStore {
    fn default() -> Self {
        MemoryStore::new()
    }
}

impl KeyStore for MemoryStore {
    fn available(&self) -> bool {
        self.claims == KeyStorage::Keychain
    }

    fn storage(&self, p: LiveProvider) -> KeyResult<KeyStorage> {
        Ok(if self.map().contains_key(p.as_str()) {
            self.claims
        } else {
            KeyStorage::None
        })
    }

    fn get(&self, p: LiveProvider) -> KeyResult<Option<ApiKey>> {
        Ok(self.map().get(p.as_str()).cloned().map(ApiKey::new))
    }

    fn set(&self, p: LiveProvider, key: &ApiKey) -> KeyResult<KeyStorage> {
        self.map().insert(p.as_str(), key.expose().to_string());
        Ok(self.claims)
    }

    fn clear(&self, p: LiveProvider) -> KeyResult<()> {
        self.map().remove(p.as_str());
        Ok(())
    }
}

/// The real store: the OS keychain, with [`MemoryStore`] as the session-only
/// fallback when the keychain is missing, locked or refuses a write.
pub struct KeyringStore {
    session: MemoryStore,
}

impl KeyringStore {
    pub fn new() -> Self {
        KeyringStore {
            session: MemoryStore::new(),
        }
    }

    fn entry(p: LiveProvider) -> KeyResult<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, p.as_str()).map_err(|e| describe(&e))
    }
}

impl Default for KeyringStore {
    fn default() -> Self {
        KeyringStore::new()
    }
}

/// A short description of a keychain failure. Never the error's own text,
/// which is the platform's and is not ours to forward.
fn describe(e: &keyring::Error) -> String {
    match e {
        keyring::Error::NoStorageAccess(_) => "the keychain is locked or refused access".into(),
        keyring::Error::NoDefaultStore | keyring::Error::PlatformFailure(_) => {
            "the keychain is not available".into()
        }
        _ => "the keychain could not complete the request".into(),
    }
}

impl KeyStore for KeyringStore {
    fn available(&self) -> bool {
        keyring::Entry::store_status().is_ok()
    }

    fn storage(&self, p: LiveProvider) -> KeyResult<KeyStorage> {
        if self.session.storage(p)? != KeyStorage::None {
            return Ok(KeyStorage::Session);
        }
        if !self.available() {
            return Ok(KeyStorage::None);
        }
        // Attributes, not the secret: asks whether the entry exists.
        match Self::entry(p)?.inner.get_attributes() {
            Ok(_) => Ok(KeyStorage::Keychain),
            Err(keyring::Error::NoEntry) => Ok(KeyStorage::None),
            Err(e) => Err(describe(&e)),
        }
    }

    fn get(&self, p: LiveProvider) -> KeyResult<Option<ApiKey>> {
        if let Some(k) = self.session.get(p)? {
            return Ok(Some(k));
        }
        if !self.available() {
            return Ok(None);
        }
        match Self::entry(p)?.get_password() {
            Ok(s) => Ok(Some(ApiKey::new(s))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(describe(&e)),
        }
    }

    fn set(&self, p: LiveProvider, key: &ApiKey) -> KeyResult<KeyStorage> {
        if self.available() {
            if let Ok(entry) = Self::entry(p) {
                if entry.set_password(key.expose()).is_ok() {
                    // A stale session copy must not shadow the saved key.
                    self.session.clear(p)?;
                    return Ok(KeyStorage::Keychain);
                }
            }
        }
        // Say so, rather than silently writing the key anywhere else.
        self.session.set(p, key)
    }

    fn clear(&self, p: LiveProvider) -> KeyResult<()> {
        self.session.clear(p)?;
        if !self.available() {
            return Ok(());
        }
        match Self::entry(p)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(describe(&e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "AIzaSy-test-secret-value-1234";

    #[test]
    fn the_session_store_round_trips_and_clears_per_provider() {
        let s = MemoryStore::new();
        assert!(!s.available(), "the fallback is not a keychain");
        assert_eq!(s.storage(LiveProvider::Gemini).unwrap(), KeyStorage::None);
        assert!(s.get(LiveProvider::Gemini).unwrap().is_none());

        let stored = s
            .set(LiveProvider::Gemini, &ApiKey::new(SECRET.into()))
            .unwrap();
        assert_eq!(stored, KeyStorage::Session);
        assert_eq!(
            s.storage(LiveProvider::Gemini).unwrap(),
            KeyStorage::Session
        );
        assert_eq!(
            s.get(LiveProvider::Gemini).unwrap().unwrap().expose(),
            SECRET
        );
        // Providers do not share a slot.
        assert_eq!(s.storage(LiveProvider::Openai).unwrap(), KeyStorage::None);

        s.clear(LiveProvider::Gemini).unwrap();
        s.clear(LiveProvider::Gemini).unwrap(); // clearing nothing is fine
        assert!(s.get(LiveProvider::Gemini).unwrap().is_none());
        assert_eq!(s.storage(LiveProvider::Gemini).unwrap(), KeyStorage::None);
    }

    #[test]
    fn the_keychain_stand_in_reports_the_keychain() {
        let s = MemoryStore::pretending_to_be_a_keychain();
        assert!(s.available());
        let stored = s
            .set(LiveProvider::Openai, &ApiKey::new(SECRET.into()))
            .unwrap();
        assert_eq!(stored, KeyStorage::Keychain);
        assert_eq!(
            s.storage(LiveProvider::Openai).unwrap(),
            KeyStorage::Keychain
        );
    }

    /// Touches the real keychain only to ask whether one exists. When there is
    /// none (CI, headless boxes) it checks the session-only fallback; when
    /// there is, it stops: a unit test must not write to a developer's keychain.
    #[test]
    fn the_real_store_falls_back_to_session_when_there_is_no_keychain() {
        let store = KeyringStore::new();
        if store.available() {
            return;
        }
        let p = LiveProvider::Gemini;
        assert_eq!(store.storage(p).unwrap(), KeyStorage::None);
        assert!(store.get(p).unwrap().is_none());
        assert_eq!(
            store.set(p, &ApiKey::new(SECRET.into())).unwrap(),
            KeyStorage::Session
        );
        assert_eq!(store.storage(p).unwrap(), KeyStorage::Session);
        assert_eq!(store.get(p).unwrap().unwrap().expose(), SECRET);
        store.clear(p).unwrap();
        assert_eq!(store.storage(p).unwrap(), KeyStorage::None);
    }

    #[test]
    fn storage_serializes_as_the_contract_strings() {
        for (v, s) in [
            (KeyStorage::Keychain, "keychain"),
            (KeyStorage::Session, "session"),
            (KeyStorage::None, "none"),
        ] {
            assert_eq!(serde_json::to_value(v).unwrap(), serde_json::json!(s));
        }
    }

    #[test]
    fn keychain_errors_never_echo_the_platform_text() {
        let e = keyring::Error::PlatformFailure(
            std::io::Error::other(format!("secret was {SECRET}")).into(),
        );
        assert!(!describe(&e).contains(SECRET));
        let e = keyring::Error::NoStorageAccess(std::io::Error::other(SECRET).into());
        assert!(!describe(&e).contains(SECRET));
    }
}
