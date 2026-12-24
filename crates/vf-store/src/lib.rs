mod codec;
mod dictations;
mod import;
mod learning;
mod meetings;
mod schema;

use anyhow::{Context, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use vf_core::{ProviderId, Result, Settings};

pub use dictations::NewTake;
pub use schema::VERSION as SCHEMA_VERSION;

/// One WAL database. `Send + Sync`; every method is short and blocking.
pub struct Store {
    conn: Mutex<Connection>,
    /// The folder that holds the database, resolved. The store deletes no file outside it, and none when in memory.
    root: Option<PathBuf>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportReport {
    pub dictations: u32,
    pub recordings: u32,
    pub segments: u32,
    /// The mapped v1 settings were written to the store (only when it held no settings document yet).
    pub settings: bool,
    pub v1_settings: Option<Settings>,
    /// v1 LLM presets whose keyring entry (`VoiceFlow / llm:<preset>`) should move to `provider:<id>`, with their
    /// new provider ids. The store cannot see the keyring, so this lists every v1 preset; the runtime moves the
    /// entries that exist.
    pub keyring: Vec<(String, ProviderId)>,
}

impl Store {
    /// Opens or creates the database and runs pending migrations.
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let conn = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        ensure!(mode.eq_ignore_ascii_case("wal"), "could not enable WAL on {} (got {mode})", path.display());
        let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let root = dir.canonicalize().with_context(|| format!("resolving {}", dir.display()))?;
        Self::init(conn, Some(root))
    }

    pub fn open_in_memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?, None)
    }

    fn init(mut conn: Connection, root: Option<PathBuf>) -> Result<Store> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")?;
        schema::migrate(&mut conn)?;
        Ok(Store { conn: Mutex::new(conn), root })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self.db().query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.db().execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// The stored document, or `Settings::default()` when there is none.
    pub fn settings(&self) -> Result<Settings> {
        let json: Option<String> =
            self.db().query_row("SELECT json FROM settings WHERE id = 1", [], |r| r.get(0)).optional()?;
        match json {
            Some(json) => Settings::from_json(&json).context("parsing stored settings"),
            None => Ok(Settings::default()),
        }
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        save_settings(&self.db(), s)
    }
}

/// The settings document in the database at `path`, opened read-only without migrating. `None` when the file or
/// the document does not exist.
pub fn read_settings(path: &Path) -> Result<Option<Settings>> {
    if !path.exists() {
        return Ok(None);
    }
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("opening {} read-only", path.display()))?;
    let json: Option<String> = conn.query_row("SELECT json FROM settings WHERE id = 1", [], |r| r.get(0)).optional()?;
    json.map(|j| Settings::from_json(&j).context("parsing stored settings")).transpose()
}

fn save_settings(conn: &Connection, s: &Settings) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (id, json) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET json = excluded.json",
        [serde_json::to_string(s)?],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_settings_is_read_only_and_tolerates_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.db");
        assert_eq!(read_settings(&path).unwrap(), None);
        assert!(!path.exists());
        let store = Store::open(&path).unwrap();
        assert_eq!(read_settings(&path).unwrap(), None);
        let mut s = Settings::default();
        s.stt.model = vf_core::ModelId("whisper-base-q8".into());
        store.save_settings(&s).unwrap();
        assert_eq!(read_settings(&path).unwrap(), Some(s));
    }
}
