//! Keyring service `VoiceFlow`, user `provider:<id>`; a 0600 file only when no keyring exists.

use anyhow::Context;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use vf_core::{ProviderId, Result};

pub const SERVICE: &str = "VoiceFlow";
const FALLBACK_FILE: &str = "secrets.json";

/// Where API keys live. The default is the OS keyring with the file fallback; tests and embedders [`install`]
/// another one.
pub trait SecretStore: Send + Sync {
    fn get(&self, user: &str) -> Result<Option<String>>;
    fn set(&self, user: &str, secret: &str) -> Result<()>;
    /// Deleting a missing entry is not an error.
    fn delete(&self, user: &str) -> Result<()>;
}

/// The store has no backend on this machine (no keyring daemon, no credential service).
#[derive(Debug)]
pub struct Unavailable(pub String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no keyring available: {}", self.0)
    }
}

impl std::error::Error for Unavailable {}

fn is_unavailable(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Unavailable>().is_some()
}

/// The platform keyring through the `keyring` crate. Returns [`Unavailable`] when the platform has none.
pub struct OsKeyring;

impl OsKeyring {
    fn entries(user: &str) -> Result<Vec<keyring::Entry>> {
        let mut entries = vec![keyring::Entry::new(SERVICE, user).map_err(keyring_err)?];
        // Python keyring on Windows stores later entries under target `<user>@<service>` (v1 used it).
        if cfg!(windows) && user.starts_with(V1_PREFIX) {
            let target = format!("{user}@{SERVICE}");
            entries.push(keyring::Entry::new_with_target(&target, SERVICE, user).map_err(keyring_err)?);
        }
        Ok(entries)
    }
}

fn keyring_err(e: keyring::Error) -> anyhow::Error {
    match e {
        keyring::Error::NoStorageAccess(inner) | keyring::Error::PlatformFailure(inner) => {
            Unavailable(inner.to_string()).into()
        }
        other => anyhow::Error::new(other).context("keyring"),
    }
}

impl SecretStore for OsKeyring {
    fn get(&self, user: &str) -> Result<Option<String>> {
        for entry in Self::entries(user)? {
            match entry.get_password() {
                Ok(s) => return Ok(Some(s)),
                Err(keyring::Error::NoEntry) => {}
                Err(e) => return Err(keyring_err(e)),
            }
        }
        Ok(None)
    }

    fn set(&self, user: &str, secret: &str) -> Result<()> {
        keyring::Entry::new(SERVICE, user).and_then(|e| e.set_password(secret)).map_err(keyring_err)
    }

    fn delete(&self, user: &str) -> Result<()> {
        for entry in Self::entries(user)? {
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => {}
                Err(e) => return Err(keyring_err(e)),
            }
        }
        Ok(())
    }
}

/// A JSON map `user -> secret` in a file with mode 0600.
pub struct FileStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl FileStore {
    pub fn new(path: impl Into<PathBuf>) -> FileStore {
        FileStore { path: path.into(), lock: Mutex::new(()) }
    }

    fn load(&self) -> Result<BTreeMap<String, String>> {
        read_map(&self.path)
    }

    fn save(&self, map: &BTreeMap<String, String>) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let tmp = self.path.with_extension("json.tmp");
        write_private(&tmp, serde_json::to_string_pretty(map)?.as_bytes())?;
        std::fs::rename(&tmp, &self.path).with_context(|| format!("writing {}", self.path.display()))?;
        Ok(())
    }
}

fn read_map(path: &Path) -> Result<BTreeMap<String, String>> {
    match std::fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s).with_context(|| format!("parsing {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(anyhow::Error::new(e).context(format!("reading {}", path.display()))),
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path).with_context(|| format!("opening {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}

impl SecretStore for FileStore {
    fn get(&self, user: &str) -> Result<Option<String>> {
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        Ok(self.load()?.remove(user))
    }

    fn set(&self, user: &str, secret: &str) -> Result<()> {
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut map = self.load()?;
        map.insert(user.to_owned(), secret.to_owned());
        self.save(&map)
    }

    fn delete(&self, user: &str) -> Result<()> {
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let mut map = self.load()?;
        if map.remove(user).is_some() {
            self.save(&map)?;
        }
        Ok(())
    }
}

/// In-memory store for tests.
#[derive(Default)]
pub struct MemoryStore(Mutex<BTreeMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, user: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap_or_else(|p| p.into_inner()).get(user).cloned())
    }

    fn set(&self, user: &str, secret: &str) -> Result<()> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).insert(user.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, user: &str) -> Result<()> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).remove(user);
        Ok(())
    }
}

/// The keyring first; the file only for operations the keyring cannot serve because it does not exist.
/// A key written to the keyring is removed from the file so it never lingers in plain text.
pub struct FallbackStore<P, F> {
    primary: P,
    file: F,
}

impl<P: SecretStore, F: SecretStore> FallbackStore<P, F> {
    pub fn new(primary: P, file: F) -> Self {
        FallbackStore { primary, file }
    }
}

impl<P: SecretStore, F: SecretStore> SecretStore for FallbackStore<P, F> {
    fn get(&self, user: &str) -> Result<Option<String>> {
        match self.primary.get(user) {
            Ok(Some(s)) => Ok(Some(s)),
            Ok(None) => self.file.get(user),
            Err(e) if is_unavailable(&e) => self.file.get(user),
            Err(e) => Err(e),
        }
    }

    fn set(&self, user: &str, secret: &str) -> Result<()> {
        match self.primary.set(user, secret) {
            Ok(()) => self.file.delete(user),
            Err(e) if is_unavailable(&e) => {
                log::warn!(target: "llm", "no keyring; storing the API key in the 0600 fallback file");
                self.file.set(user, secret)
            }
            Err(e) => Err(e),
        }
    }

    fn delete(&self, user: &str) -> Result<()> {
        match self.primary.delete(user) {
            Ok(()) => {}
            Err(e) if is_unavailable(&e) => {}
            Err(e) => return Err(e),
        }
        self.file.delete(user)
    }
}

/// `$VOICEFLOW_DATA_DIR/secrets.json`, else `dirs::data_local_dir()/VoiceFlow/secrets.json` (CONTRACTS §2).
pub fn fallback_path() -> PathBuf {
    let dir = std::env::var_os("VOICEFLOW_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|d| d.join("VoiceFlow")))
        .unwrap_or_else(|| PathBuf::from(".VoiceFlow"));
    dir.join(FALLBACK_FILE)
}

/// v1's fallback file, read only: `~/.VoiceFlow/secrets.json`, a map `preset -> key`.
pub fn v1_fallback_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".VoiceFlow").join(FALLBACK_FILE))
}

static STORE: RwLock<Option<Arc<dyn SecretStore>>> = RwLock::new(None);

/// Replaces the process-wide store.
pub fn install(store: Arc<dyn SecretStore>) {
    *STORE.write().unwrap_or_else(|p| p.into_inner()) = Some(store);
}

fn store() -> Arc<dyn SecretStore> {
    if let Some(s) = STORE.read().unwrap_or_else(|p| p.into_inner()).as_ref() {
        return s.clone();
    }
    let mut w = STORE.write().unwrap_or_else(|p| p.into_inner());
    w.get_or_insert_with(|| Arc::new(FallbackStore::new(OsKeyring, FileStore::new(fallback_path())))).clone()
}

pub fn user(id: &ProviderId) -> String {
    format!("provider:{}", id.0)
}

const V1_PREFIX: &str = "llm:";

pub fn get(id: &ProviderId) -> Result<Option<String>> {
    store().get(&user(id))
}

pub fn set(id: &ProviderId, key: &str) -> Result<()> {
    anyhow::ensure!(!key.trim().is_empty(), "empty API key");
    store().set(&user(id), key.trim())
}

pub fn delete(id: &ProviderId) -> Result<()> {
    store().delete(&user(id))
}

/// Copies v1's `VoiceFlow / llm:<preset>` entry to `provider:<id>`, keeping the v1 entry. Returns whether one existed.
pub fn migrate_v1(preset: &str, id: &ProviderId) -> Result<bool> {
    migrate_v1_in(store().as_ref(), v1_fallback_path().as_deref(), preset, id)
}

/// [`migrate_v1`] against an explicit store and v1 fallback file. Neither the v1 file nor the v1 keyring entry is
/// ever written or deleted (v1 may still be installed). An existing v2 key wins over the v1 one.
pub fn migrate_v1_in(store: &dyn SecretStore, v1_file: Option<&Path>, preset: &str, id: &ProviderId) -> Result<bool> {
    let old = format!("{V1_PREFIX}{preset}");
    let new = user(id);
    let in_keyring = store.get(&old)?;
    let value = match &in_keyring {
        Some(v) => Some(v.clone()),
        None => match v1_file {
            Some(p) => read_map(p).unwrap_or_default().remove(preset),
            None => None,
        },
    };
    let Some(value) = value.filter(|v| !v.trim().is_empty()) else {
        return Ok(false);
    };
    if store.get(&new)?.is_none() {
        store.set(&new, value.trim())?;
        anyhow::ensure!(
            store.get(&new)?.as_deref() == Some(value.trim()),
            "migrated key for {} did not read back",
            id.0
        );
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoKeyring;

    impl SecretStore for NoKeyring {
        fn get(&self, _: &str) -> Result<Option<String>> {
            Err(Unavailable("test".into()).into())
        }
        fn set(&self, _: &str, _: &str) -> Result<()> {
            Err(Unavailable("test".into()).into())
        }
        fn delete(&self, _: &str) -> Result<()> {
            Err(Unavailable("test".into()).into())
        }
    }

    struct Broken;

    impl SecretStore for Broken {
        fn get(&self, _: &str) -> Result<Option<String>> {
            anyhow::bail!("locked")
        }
        fn set(&self, _: &str, _: &str) -> Result<()> {
            anyhow::bail!("locked")
        }
        fn delete(&self, _: &str) -> Result<()> {
            anyhow::bail!("locked")
        }
    }

    #[test]
    fn file_store_round_trip_with_0600() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("secrets.json");
        let f = FileStore::new(&path);
        assert_eq!(f.get("provider:groq").unwrap(), None);
        f.set("provider:groq", "gsk_test").unwrap();
        f.set("provider:openai", "sk_test").unwrap();
        assert_eq!(f.get("provider:groq").unwrap().as_deref(), Some("gsk_test"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        f.delete("provider:groq").unwrap();
        f.delete("provider:missing").unwrap();
        assert_eq!(f.get("provider:groq").unwrap(), None);
        assert_eq!(f.get("provider:openai").unwrap().as_deref(), Some("sk_test"));
    }

    #[test]
    fn falls_back_to_file_only_without_keyring() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        let s = FallbackStore::new(NoKeyring, FileStore::new(&path));
        s.set("provider:groq", "k1").unwrap();
        assert_eq!(s.get("provider:groq").unwrap().as_deref(), Some("k1"));
        assert!(path.exists());
        s.delete("provider:groq").unwrap();
        assert_eq!(s.get("provider:groq").unwrap(), None);

        let path2 = dir.path().join("unused.json");
        let s = FallbackStore::new(MemoryStore::default(), FileStore::new(&path2));
        s.set("provider:groq", "k2").unwrap();
        assert_eq!(s.get("provider:groq").unwrap().as_deref(), Some("k2"));
        assert!(!path2.exists(), "file written although a keyring exists");
    }

    #[test]
    fn keyring_write_clears_stale_file_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets.json");
        FileStore::new(&path).set("provider:groq", "old").unwrap();
        let s = FallbackStore::new(MemoryStore::default(), FileStore::new(&path));
        assert_eq!(s.get("provider:groq").unwrap().as_deref(), Some("old"));
        s.set("provider:groq", "new").unwrap();
        assert_eq!(FileStore::new(&path).get("provider:groq").unwrap(), None);
        assert_eq!(s.get("provider:groq").unwrap().as_deref(), Some("new"));
    }

    #[test]
    fn keyring_errors_other_than_missing_backend_propagate() {
        let dir = tempfile::tempdir().unwrap();
        let s = FallbackStore::new(Broken, FileStore::new(dir.path().join("secrets.json")));
        assert!(s.set("provider:groq", "k").is_err());
        assert!(s.get("provider:groq").is_err());
        assert!(!dir.path().join("secrets.json").exists());
    }

    #[test]
    fn migrate_v1_copies_keyring_entry_and_keeps_it() {
        let s = MemoryStore::default();
        s.set("llm:groq", "gsk_v1").unwrap();
        let id = ProviderId("groq".into());
        assert!(migrate_v1_in(&s, None, "groq", &id).unwrap());
        assert_eq!(s.get("provider:groq").unwrap().as_deref(), Some("gsk_v1"));
        assert_eq!(s.get("llm:groq").unwrap().as_deref(), Some("gsk_v1"));
        assert!(migrate_v1_in(&s, None, "groq", &id).unwrap());
        assert_eq!(s.get("provider:groq").unwrap().as_deref(), Some("gsk_v1"));
    }

    #[test]
    fn migrate_v1_reads_v1_file_without_writing_it() {
        let dir = tempfile::tempdir().unwrap();
        let v1 = dir.path().join("secrets.json");
        std::fs::write(&v1, r#"{"openai": "sk_v1", "groq": "gsk_v1"}"#).unwrap();
        let before = std::fs::read(&v1).unwrap();
        let s = MemoryStore::default();
        let id = ProviderId("openai".into());
        assert!(migrate_v1_in(&s, Some(&v1), "openai", &id).unwrap());
        assert_eq!(s.get("provider:openai").unwrap().as_deref(), Some("sk_v1"));
        assert_eq!(std::fs::read(&v1).unwrap(), before);
        assert!(!migrate_v1_in(&s, Some(&v1), "ollama", &ProviderId("ollama".into())).unwrap());
        assert!(!migrate_v1_in(&s, Some(&dir.path().join("missing.json")), "x", &id).unwrap());
    }

    #[test]
    fn migrate_v1_keeps_existing_v2_key() {
        let s = MemoryStore::default();
        s.set("llm:groq", "gsk_v1").unwrap();
        s.set("provider:groq", "gsk_v2").unwrap();
        assert!(migrate_v1_in(&s, None, "groq", &ProviderId("groq".into())).unwrap());
        assert_eq!(s.get("provider:groq").unwrap().as_deref(), Some("gsk_v2"));
        assert_eq!(s.get("llm:groq").unwrap().as_deref(), Some("gsk_v1"));
    }

    #[test]
    fn user_names_follow_contract() {
        assert_eq!(user(&ProviderId("lmstudio".into())), "provider:lmstudio");
    }
}
