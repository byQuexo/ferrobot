//! Provider keys, connector and sign-in tokens, link and archive keys: kept in the OS keychain
//! (headless CI only: a plaintext file), never in SQLite, a sandbox, a log or an event.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::error::ApiError;
use crate::lock;

const SERVICE: &str = "ferrobot";
/// macOS asks once per keychain item whenever the app changes (each unsigned build is a new app
/// to it), so there all secrets share the item `ALL`; elsewhere each has its own.
const ONE_ITEM: bool = cfg!(target_os = "macos");
const ALL: &str = "all-secrets";
/// Held while `ALL` is read and written back.
static VAULT: Mutex<()> = Mutex::new(());

#[derive(Clone)]
pub enum SecretStore {
    /// macOS Keychain, Windows Credential Manager or the Secret Service.
    Keyring,
    /// Plaintext JSON file (mode 0600). For headless CI without a keychain.
    File(PathBuf, Arc<Mutex<()>>),
    /// In memory; for tests and embedding.
    Memory(Arc<Mutex<BTreeMap<String, String>>>),
}

impl std::fmt::Debug for SecretStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Self::Keyring => "keyring",
            Self::File(..) => "file",
            Self::Memory(_) => "memory",
        };
        write!(f, "SecretStore({kind})")
    }
}

impl Default for SecretStore {
    fn default() -> Self {
        Self::Memory(Arc::default())
    }
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    ApiError::Internal(format!("secret store: {e}"))
}

impl SecretStore {
    pub fn file(path: PathBuf) -> Self {
        Self::File(path, Arc::default())
    }

    /// Fails if the OS keychain cannot be used on this machine.
    pub fn check_keyring() -> Result<(), String> {
        keyring::Entry::store_status()
            .as_ref()
            .map_err(ToString::to_string)
            .copied()
    }

    pub async fn get(&self, key: &str) -> Result<Option<String>, ApiError> {
        let key = key.to_owned();
        self.run(move |store| match store {
            Self::Keyring if ONE_ITEM => vault_get(&Keychain, &key),
            Self::Keyring => Keychain.get(&key),
            Self::File(path, _) => Ok(read_file(path)?.remove(&key)),
            Self::Memory(map) => Ok(lock(map).get(&key).cloned()),
        })
        .await
    }

    pub async fn set(&self, key: &str, value: &str) -> Result<(), ApiError> {
        let (key, value) = (key.to_owned(), value.to_owned());
        self.run(move |store| match store {
            Self::Keyring if ONE_ITEM => vault_set(&Keychain, &key, &value),
            Self::Keyring => Keychain.set(&key, &value),
            Self::File(path, _) => {
                let mut all = read_file(path)?;
                all.insert(key, value);
                write_file(path, &all)
            }
            Self::Memory(map) => {
                lock(map).insert(key, value);
                Ok(())
            }
        })
        .await
    }

    /// A random 32-byte key kept under `key`, made on first use. A stored value that is not such
    /// a key is an error: replacing it would lose whatever the old key protects.
    pub async fn key32(&self, key: &str) -> Result<[u8; 32], String> {
        if let Some(hex) = self.get(key).await.map_err(|e| e.to_string())? {
            let mut bytes = [0; 32];
            hex::decode_to_slice(hex.trim(), &mut bytes)
                .map_err(|_| format!("{key} in the secret store is not a 32-byte key"))?;
            return Ok(bytes);
        }
        let mut bytes = [0; 32];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
            .map_err(|_| "no system randomness".to_owned())?;
        self.set(key, &hex::encode(bytes))
            .await
            .map_err(|e| e.to_string())?;
        Ok(bytes)
    }

    /// Removes a secret; a missing one is not an error.
    pub async fn delete(&self, key: &str) -> Result<(), ApiError> {
        let key = key.to_owned();
        self.run(move |store| match store {
            Self::Keyring if ONE_ITEM => vault_delete(&Keychain, &key),
            Self::Keyring => Keychain.delete(&key),
            Self::File(path, _) => {
                let mut all = read_file(path)?;
                if all.remove(&key).is_some() {
                    write_file(path, &all)?;
                }
                Ok(())
            }
            Self::Memory(map) => {
                lock(map).remove(&key);
                Ok(())
            }
        })
        .await
    }

    /// Runs `f` on the blocking pool (keychains block), serialised for the file and shared item.
    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Self) -> StoreResult<T> + Send + 'static,
    ) -> Result<T, ApiError> {
        let store = self.clone();
        tokio::task::spawn_blocking(move || {
            let _guard = match &store {
                Self::File(_, gate) => Some(lock(gate)),
                Self::Keyring if ONE_ITEM => Some(lock(&VAULT)),
                _ => None,
            };
            f(&store)
        })
        .await
        .map_err(internal)?
        .map_err(internal)
    }
}

type StoreResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Keychain items of the `ferrobot` service, by account.
trait Items {
    fn get(&self, account: &str) -> StoreResult<Option<String>>;
    fn set(&self, account: &str, value: &str) -> StoreResult<()>;
    /// A missing item is not an error.
    fn delete(&self, account: &str) -> StoreResult<()>;
}

struct Keychain;

impl Items for Keychain {
    fn get(&self, account: &str) -> StoreResult<Option<String>> {
        match keyring::Entry::new(SERVICE, account)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn set(&self, account: &str, value: &str) -> StoreResult<()> {
        Ok(keyring::Entry::new(SERVICE, account)?.set_password(value)?)
    }

    fn delete(&self, account: &str) -> StoreResult<()> {
        match keyring::Entry::new(SERVICE, account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

fn read_all(items: &impl Items) -> StoreResult<BTreeMap<String, String>> {
    Ok(match items.get(ALL)? {
        Some(json) => serde_json::from_str(&json)?,
        None => BTreeMap::new(),
    })
}

fn write_all(items: &impl Items, all: &BTreeMap<String, String>) -> StoreResult<()> {
    items.set(ALL, &serde_json::to_string(all)?)
}

/// A secret from the shared item; one an older daemon kept in its own item moves in on first use.
fn vault_get(items: &impl Items, key: &str) -> StoreResult<Option<String>> {
    let mut all = read_all(items)?;
    if let Some(value) = all.get(key) {
        return Ok(Some(value.clone()));
    }
    let Some(old) = items.get(key)? else {
        return Ok(None);
    };
    all.insert(key.to_owned(), old.clone());
    write_all(items, &all)?;
    drop_old(items, key);
    Ok(Some(old))
}

fn vault_set(items: &impl Items, key: &str, value: &str) -> StoreResult<()> {
    let mut all = read_all(items)?;
    all.insert(key.to_owned(), value.to_owned());
    write_all(items, &all)?;
    drop_old(items, key);
    Ok(())
}

/// Removes an older daemon's own item once the shared one holds the secret. Best effort: the
/// shared item is read first, so a copy left behind (macOS may ask, and the operator may
/// decline) is never used.
fn drop_old(items: &impl Items, key: &str) {
    if let Err(e) = items.delete(key) {
        tracing::warn!(key, error = %e, "cannot remove an old keychain item");
    }
}

fn vault_delete(items: &impl Items, key: &str) -> StoreResult<()> {
    let mut all = read_all(items)?;
    if all.remove(key).is_some() {
        write_all(items, &all)?;
    }
    items.delete(key)
}

fn read_file(path: &PathBuf) -> StoreResult<BTreeMap<String, String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e.into()),
    }
}

/// Creates a new file only its owner can read (mode 0600); fails if `path` exists.
pub(crate) fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

fn write_file(path: &PathBuf, all: &BTreeMap<String, String>) -> StoreResult<()> {
    let tmp = path.with_extension("tmp");
    // A planted tmp file (or symlink) would keep its own mode; start fresh.
    match std::fs::remove_file(&tmp) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    std::io::Write::write_all(&mut create_private(&tmp)?, &serde_json::to_vec(all)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn roundtrip(store: &SecretStore) {
        assert_eq!(store.get("provider:a").await.unwrap(), None);
        store.set("provider:a", "sk-1").await.unwrap();
        store.set("provider:b", "sk-2").await.unwrap();
        assert_eq!(
            store.get("provider:a").await.unwrap().as_deref(),
            Some("sk-1")
        );
        store.delete("provider:a").await.unwrap();
        store.delete("provider:a").await.unwrap();
        assert_eq!(store.get("provider:a").await.unwrap(), None);
        assert_eq!(
            store.get("provider:b").await.unwrap().as_deref(),
            Some("sk-2")
        );
    }

    #[tokio::test]
    async fn memory_and_file_stores() {
        roundtrip(&SecretStore::default()).await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A world-readable leftover tmp file must not pass its mode on.
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, b"{}").unwrap();
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        roundtrip(&SecretStore::file(path.clone())).await;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[derive(Default)]
    struct Fake(Mutex<BTreeMap<String, String>>);

    impl Items for Fake {
        fn get(&self, account: &str) -> StoreResult<Option<String>> {
            Ok(lock(&self.0).get(account).cloned())
        }
        fn set(&self, account: &str, value: &str) -> StoreResult<()> {
            lock(&self.0).insert(account.to_owned(), value.to_owned());
            Ok(())
        }
        fn delete(&self, account: &str) -> StoreResult<()> {
            if account == "locked" {
                return Err("declined".into());
            }
            lock(&self.0).remove(account);
            Ok(())
        }
    }

    #[test]
    fn secrets_share_one_item_and_older_ones_move_in() {
        let items = Fake::default();
        items.set("provider:a", "sk-old").unwrap();
        items.set("provider:c", "sk-stale").unwrap();
        assert_eq!(
            vault_get(&items, "provider:a").unwrap().as_deref(),
            Some("sk-old")
        );
        assert_eq!(items.get("provider:a").unwrap(), None, "moved in");
        vault_set(&items, "provider:b", "sk-2").unwrap();
        vault_set(&items, "provider:c", "sk-new").unwrap();
        assert_eq!(items.get("provider:c").unwrap(), None, "no stale copy");
        vault_delete(&items, "provider:a").unwrap();
        assert_eq!(vault_get(&items, "provider:a").unwrap(), None);
        assert_eq!(vault_get(&items, "missing").unwrap(), None);
        // macOS may refuse to remove an old item, e.g. when the operator declines its prompt.
        items.set("locked", "sk-3").unwrap();
        assert_eq!(
            vault_get(&items, "locked").unwrap().as_deref(),
            Some("sk-3"),
            "read although the old item stays"
        );
        assert!(
            vault_delete(&items, "locked").is_err(),
            "a delete that leaves a copy says so"
        );
        lock(&items.0).remove("locked");
        let accounts: Vec<String> = lock(&items.0).keys().cloned().collect();
        assert_eq!(accounts, [ALL], "one item");
        let all: BTreeMap<String, String> =
            serde_json::from_str(&items.get(ALL).unwrap().unwrap()).unwrap();
        assert_eq!(
            all.into_iter().collect::<Vec<_>>(),
            [
                ("provider:b".to_owned(), "sk-2".to_owned()),
                ("provider:c".to_owned(), "sk-new".to_owned())
            ]
        );
    }

    #[test]
    fn debug_never_shows_secrets() {
        let store = SecretStore::default();
        if let SecretStore::Memory(map) = &store {
            lock(map).insert("k".into(), "sk-secret".into());
        }
        assert_eq!(format!("{store:?}"), "SecretStore(memory)");
    }
}
