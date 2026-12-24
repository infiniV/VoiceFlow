//! Opening the database at start, whatever state it is in. The app always gets a store it can use:
//!
//! - the user's own, brought up to date, with a copy from before in `backups/`;
//! - when that file is newer than this build, can't be brought up to date or can't be opened: `voiceflow-side.db` beside
//!   it. The file itself is not touched. The first start that can open it again adds the side one's rows to it;
//! - when it is damaged: a new one holding what could still be read. The damaged file is kept;
//! - when nothing can be written: one in memory.

use crate::import::frozen;
use crate::{Store, schema};
use anyhow::{Context, anyhow, ensure};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use vf_core::{Result, Retention, remove_inside};

pub(crate) const BACKUPS: &str = "backups";
const SIDE: &str = "voiceflow-side.db";
/// What a damaged database is copied into.
const NEW: &str = "voiceflow-new.db";
const DAMAGED: &str = "voiceflow-damaged-";
pub(crate) const OLD_SETTINGS: &str = "settings-unreadable-";
const KEEP_BACKUPS: usize = 2;
/// Names a side database, so its rows are added once even if the app dies before the file is put away.
const SIDE_ID: &str = "side_id";

/// Why the user's own database is not the one in use, or no longer the same one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// A newer VoiceFlow wrote it.
    Newer,
    /// It could not be brought up to date.
    NotMigrated,
    /// It is there and can't be opened.
    Closed,
    /// It was damaged and is kept under this name.
    Damaged { kept: String },
    /// Nothing can be written to the data folder.
    ReadOnly,
}

impl Trouble {
    /// Is the store in use a stand-in, with the user's history elsewhere?
    pub fn stand_in(&self) -> bool {
        !matches!(self, Trouble::Damaged { .. })
    }
}

/// Opens the database at `path` for the app. Fails only when SQLite itself does not work.
pub fn open_for_app(path: &Path) -> Result<(Store, Option<Trouble>)> {
    let dir = path.parent().unwrap_or(Path::new("."));
    if let Err(e) = writable(dir) {
        log::error!("nothing can be written to {}: {e}", dir.display());
        return Ok((in_memory(path)?, Some(Trouble::ReadOnly)));
    }
    let trouble = match open_checked(path) {
        Ok(store) => {
            absorb_side(&store, dir);
            return Ok((store, None));
        }
        Err((trouble, e)) => {
            log::error!("{}: {trouble:?}: {e:#}", path.display());
            trouble
        }
    };
    if let Trouble::Damaged { .. } = trouble {
        match replace_damaged(path) {
            Ok((store, kept)) => {
                absorb_side(&store, dir);
                return Ok((store, Some(Trouble::Damaged { kept })));
            }
            Err(e) => log::error!("replacing the damaged {}: {e:#}", path.display()),
        }
    }
    let trouble = if trouble.stand_in() { trouble } else { Trouble::Closed };
    match open_side(path, &dir.join(SIDE)) {
        Ok(store) => Ok((store, Some(trouble))),
        Err(e) => {
            log::error!("the side database: {e:#}");
            Ok((in_memory(path)?, Some(Trouble::ReadOnly)))
        }
    }
}

fn writable(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(format!(".write-test-{}", std::process::id()));
    std::fs::write(&probe, "")?;
    remove_inside(dir, &probe).map(|_| ())
}

fn in_memory(path: &Path) -> Result<Store> {
    let store = Store::open_in_memory()?;
    if let Err(e) = seed(&store, path) {
        log::warn!("reading settings from {}: {e:#}", path.display());
    }
    Ok(store)
}

fn read_only(path: &Path) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    match conn.query_row("PRAGMA schema_version", [], |_| Ok(())) {
        // In a folder that can't be written to, SQLite can't make the files it reads a WAL database with.
        Err(e) if matches!(e.sqlite_error_code(), Some(ErrorCode::CannotOpen | ErrorCode::ReadOnly)) => {
            Connection::open_with_flags(frozen(path), flags | OpenFlags::SQLITE_OPEN_URI)
        }
        r => r.map(|()| conn),
    }
}

type Refused = (Trouble, anyhow::Error);

fn refused(e: anyhow::Error, otherwise: Trouble) -> Refused {
    let damaged = e
        .chain()
        .filter_map(|c| c.downcast_ref::<rusqlite::Error>())
        .any(|e| matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)));
    (if damaged { Trouble::Damaged { kept: String::new() } } else { otherwise }, e)
}

/// Opens the user's own database. Everything that can go wrong is found before anything is written to it.
fn open_checked(path: &Path) -> std::result::Result<Store, Refused> {
    let closed = |e: anyhow::Error| refused(e, Trouble::Closed);
    if path.metadata().is_ok_and(|m| m.len() > 0) {
        let conn = read_only(path).map_err(|e| closed(e.into()))?;
        let version = schema::version(&conn).map_err(closed)?;
        if version > schema::VERSION {
            return Err((Trouble::Newer, anyhow!("schema {version}, this build knows {}", schema::VERSION)));
        }
        let stale_index = check(&conn).map_err(closed)?;
        drop(conn);
        if stale_index {
            log::warn!("the search index does not match the history; rebuilding it");
            Connection::open(path)
                .and_then(|c| c.execute_batch("INSERT INTO dictations_fts(dictations_fts) VALUES ('rebuild')"))
                .map_err(|e| closed(e.into()))?;
        }
    }
    let (mut conn, root) = Store::connect(path).map_err(closed)?;
    schema::migrate(&mut conn, Some(path)).map_err(|e| refused(e, Trouble::NotMigrated))?;
    Ok(Store::with(conn, Some(root)))
}

/// Reads every page. Fails when some are damaged; says whether only the search index is wrong.
fn check(conn: &Connection) -> Result<bool> {
    let mut stmt = conn.prepare("PRAGMA quick_check(20)")?;
    let found = stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut stale_index = false;
    for line in found.iter().filter(|l| *l != "ok") {
        if line.contains("dictations_fts") || line.contains("inverted index") {
            stale_index = true;
        } else if !line.starts_with("NULL value in") && !line.starts_with("CHECK constraint") {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
                Some(line.clone()),
            )
            .into());
        }
    }
    Ok(stale_index)
}

/// Copies the database to `backups/<name>-schema<n>.db` and keeps the newest copies.
pub(crate) fn back_up(conn: &Connection, path: &Path, version: i64) -> Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let backups = dir.join(BACKUPS);
    std::fs::create_dir_all(&backups).with_context(|| format!("creating {}", backups.display()))?;
    let stem = format!("{}-schema", path.file_stem().unwrap_or_default().to_string_lossy());
    let tmp = backups.join(format!("{stem}.tmp"));
    remove_inside(dir, &tmp)?;
    let target = tmp.to_str().context("the data folder's name is not text")?;
    conn.execute("VACUUM INTO ?1", [target]).context("copying the database")?;
    std::fs::OpenOptions::new().write(true).open(&tmp)?.sync_all()?;
    let copy = backups.join(format!("{stem}{version}.db"));
    std::fs::rename(&tmp, &copy)?;
    log::info!("copied the database to {}", copy.display());
    let mut copies: Vec<(i64, PathBuf)> = files(&backups)
        .into_iter()
        .filter_map(|p| Some((p.file_name()?.to_str()?.strip_prefix(&stem)?.strip_suffix(".db")?.parse().ok()?, p)))
        .collect();
    copies.sort();
    for (_, old) in copies.iter().rev().skip(KEEP_BACKUPS) {
        remove_inside(dir, old)?;
    }
    Ok(())
}

fn files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// Now, as part of a file name.
pub(crate) fn stamp() -> String {
    let now = Connection::open_in_memory()
        .and_then(|c| c.query_row("SELECT strftime('%Y%m%d-%H%M%S-%f', 'now')", [], |r| r.get::<_, String>(0)));
    now.unwrap_or_default().replace('.', "")
}

/// Moves a database with the files SQLite keeps beside it.
fn move_db(from: &Path, to: &Path) -> Result<()> {
    for end in ["-wal", "-shm", ""] {
        let with = |p: &Path| PathBuf::from(format!("{}{end}", p.display()));
        match std::fs::rename(with(from), with(to)) {
            Err(e) if !end.is_empty() && e.kind() == std::io::ErrorKind::NotFound => {}
            r => r.with_context(|| format!("moving {}", with(from).display()))?,
        }
    }
    Ok(())
}

// --- the side database ---

fn open_side(path: &Path, side: &Path) -> Result<Store> {
    let store = match open_checked(side) {
        Ok(store) => store,
        Err((trouble, e)) => {
            log::error!("{}: {trouble:?}: {e:#}", side.display());
            move_db(side, &side.with_file_name(format!("{DAMAGED}side-{}.db", stamp())))?;
            open_checked(side).map_err(|(_, e)| e)?
        }
    };
    if store.meta(SIDE_ID)?.is_none() {
        if let Err(e) = seed(&store, path) {
            log::warn!("settings and words from {}: {e:#}", path.display());
        }
        store.set_meta(SIDE_ID, &stamp())?;
    }
    Ok(store)
}

/// Copies the settings, services and words of the database at `path` as far as they can be read.
fn seed(store: &Store, path: &Path) -> Result<()> {
    ensure!(path.is_file(), "no database");
    copy_from(store, path, &["settings", "providers", "dictionary", "rules"])
}

fn copy_from(store: &Store, path: &Path, tables: &[&str]) -> Result<()> {
    let from = read_only(path)?;
    let mut conn = store.db();
    let tx = conn.transaction()?;
    for table in tables {
        match copy_table(&from, &tx, table) {
            Ok((n, 0)) => log::info!("copied {n} {table}"),
            Ok((n, lost)) => log::warn!("copied {n} {table}, {lost} could not be read"),
            Err(e) => log::warn!("{table} could not be read: {e:#}"),
        }
    }
    tx.commit()?;
    Ok(())
}

fn columns(conn: &Connection, schema: &str, table: &str) -> Result<BTreeSet<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA {schema}.table_info({table})"))?;
    Ok(stmt.query_map([], |r| r.get(1))?.collect::<rusqlite::Result<_>>()?)
}

/// Copies a table row by row, so a row that can't be read costs only itself. Returns (copied, lost).
fn copy_table(from: &Connection, to: &Connection, table: &str) -> Result<(usize, usize)> {
    let cols: Vec<String> = columns(from, "main", table)?.intersection(&columns(to, "main", table)?).cloned().collect();
    ensure!(!cols.is_empty(), "no such table");
    // From both ends: a damaged page stops the walk, and what lies behind it is reached from the other side.
    let mut ids = BTreeSet::new();
    for order in ["ASC", "DESC"] {
        let mut stmt = from.prepare(&format!("SELECT rowid FROM {table} ORDER BY rowid {order}"))?;
        let mut rows = stmt.query([])?;
        while let Ok(Some(r)) = rows.next() {
            if !ids.insert(r.get::<_, i64>(0)?) && order == "DESC" {
                break;
            }
        }
    }
    let list = cols.join(", ");
    let marks = vec!["?"; cols.len()].join(", ");
    let mut get = from.prepare(&format!("SELECT {list} FROM {table} WHERE rowid = ?1"))?;
    let mut put = to.prepare(&format!("INSERT OR REPLACE INTO {table} ({list}) VALUES ({marks})"))?;
    let (mut copied, mut lost) = (0, 0);
    for id in ids {
        let row = get.query_row([id], |r| {
            (0..cols.len()).map(|i| r.get(i)).collect::<rusqlite::Result<Vec<rusqlite::types::Value>>>()
        });
        match row.and_then(|values| put.execute(rusqlite::params_from_iter(values))) {
            Ok(_) => copied += 1,
            Err(_) => lost += 1,
        }
    }
    Ok((copied, lost))
}

/// Adds what was dictated into the side database to the user's own, and puts the side one away.
fn absorb_side(store: &Store, dir: &Path) {
    let side = dir.join(SIDE);
    if !side.exists() {
        return;
    }
    if let Err(e) = absorb(store, &side).and_then(|()| {
        std::fs::create_dir_all(dir.join(BACKUPS))?;
        move_db(&side, &dir.join(BACKUPS).join(format!("voiceflow-side-{}.db", stamp())))
    }) {
        log::error!("adding what was dictated meanwhile: {e:#}");
    }
}

fn absorb(store: &Store, side: &Path) -> Result<()> {
    // Brings it to this build's schema first.
    let id = open_checked(side).map_err(|(_, e)| e)?.meta(SIDE_ID)?.unwrap_or_default();
    let mut conn = store.db();
    conn.execute("ATTACH ?1 AS side", [side.to_str().context("the data folder's name is not text")?])?;
    let done = absorb_attached(&mut conn, &format!("absorbed:{id}"));
    conn.execute("DETACH side", [])?;
    done
}

fn absorb_attached(conn: &mut Connection, token: &str) -> Result<()> {
    let tx = conn.transaction()?;
    if tx.query_row("SELECT 1 FROM main.meta WHERE key = ?1", [token], |_| Ok(())).optional()?.is_some() {
        return Ok(());
    }
    let after = |table: &str| -> Result<i64> {
        Ok(tx.query_row(&format!("SELECT coalesce(max(id), 0) FROM main.{table}"), [], |r| r.get(0))?)
    };
    let (takes, meetings) = (after("dictations")?, after("recordings")?);
    // INSERT with every column but `id`; `changed` replaces some of them.
    let add = |table: &str, id: Option<i64>, changed: &[(&str, String)], rest: &str| -> Result<usize> {
        let mut cols = columns(&tx, "main", table)?;
        cols.remove("id");
        let from: Vec<String> = cols
            .iter()
            .map(|c| changed.iter().find(|(n, _)| n == c).map_or(format!("s.{c}"), |(_, v)| v.clone()))
            .collect();
        let cols: Vec<String> = cols.into_iter().collect();
        let (id_col, id_from) = id.map_or(Default::default(), |n| ("id, ", format!("s.id + {n}, ")));
        let sql = format!(
            "INSERT OR IGNORE INTO main.{table} ({id_col}{}) SELECT {id_from}{} FROM side.{table} s {rest}",
            cols.join(", "),
            from.join(", ")
        );
        Ok(tx.execute(&sql, [])?)
    };
    let new_takes = add("dictations", Some(takes), &[], "")?;
    add("corrections", None, &[("dictation_id", format!("s.dictation_id + {takes}"))], "")?;
    let new_meetings = add("recordings", Some(meetings), &[], "")?;
    add("recording_segments", None, &[("recording_id", format!("s.recording_id + {meetings}"))], "")?;
    add("providers", None, &[], "")?;
    add("dictionary", None, &[], "")?;
    add(
        "rules",
        None,
        &[("entry_id", "m.id".into())],
        "LEFT JOIN side.dictionary d ON d.id = s.entry_id LEFT JOIN main.dictionary m ON m.term = d.term AND m.kind = d.kind \
         WHERE NOT EXISTS (SELECT 1 FROM main.rules r WHERE r.entry_id IS m.id AND lower(r.pattern) = lower(s.pattern))",
    )?;
    tx.execute("INSERT INTO main.meta (key, value) VALUES (?1, datetime('now'))", [token])?;
    tx.commit()?;
    log::info!("added {new_takes} dictations and {new_meetings} meetings from the side database");
    Ok(())
}

// --- a damaged database ---

/// Makes a new database from what can still be read, puts it in place, and returns the damaged one's new name.
fn replace_damaged(path: &Path) -> Result<(Store, String)> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let fresh = dir.join(NEW);
    for end in ["", "-wal", "-shm"] {
        remove_inside(dir, Path::new(&format!("{NEW}{end}")))?;
    }
    let store = Store::open(&fresh)?;
    let tables = [
        "meta",
        "settings",
        "providers",
        "dictionary",
        "rules",
        "dictations",
        "corrections",
        "recordings",
        "recording_segments",
    ];
    if let Err(e) = copy_from(&store, path, &tables) {
        log::warn!("nothing could be read from {}: {e:#}", path.display());
    }
    drop(store);
    let kept = format!("{DAMAGED}{}.db", stamp());
    move_db(path, &dir.join(&kept))?;
    let wal = dir.join(format!("{kept}-wal"));
    if wal.metadata().is_ok_and(|m| m.len() == 0) {
        // Left by reading it; there is nothing in them.
        remove_inside(dir, &wal)?;
        remove_inside(dir, Path::new(&format!("{kept}-shm")))?;
    }
    move_db(&fresh, path)?;
    Ok((Store::open(path)?, kept))
}

// --- old copies ---

/// The files in the data folder that hold older copies of the user's data.
fn copies(root: &Path) -> Vec<PathBuf> {
    let kept = files(root).into_iter().filter(|p| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with(DAMAGED) || name.starts_with(OLD_SETTINGS)
    });
    files(&root.join(BACKUPS)).into_iter().chain(kept).collect()
}

impl Store {
    /// Copies follow the history setting too: deletes those older than it allows.
    pub fn sweep_copies(&self, retention: Retention) -> Result<usize> {
        let (Some(days), Some(root)) = (retention.days(), &self.root) else { return Ok(0) };
        let age = std::time::Duration::from_secs(u64::from(days) * 24 * 60 * 60);
        let mut gone = 0;
        for file in copies(root) {
            let old = file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > age));
            gone += usize::from(old && remove_inside(root, &file)?);
        }
        Ok(gone)
    }

    /// Deletes the database at `path` with every copy and stand-in of it beside it, and goes on with a new, empty one.
    /// The rows are gone with the file, so nothing of them stays in its free pages. When a file can't be deleted the rest
    /// goes all the same, and the error names it.
    pub fn start_over(&self, path: &Path) -> Result<()> {
        let dir = self.root.as_deref().context("nothing can be written to the data folder")?;
        let mut conn = self.db();
        // Closes the file: Windows deletes none that is open.
        *conn = Connection::open_in_memory()?;
        let with = |p: &Path| ["-wal", "-shm", ""].map(|end| PathBuf::from(format!("{}{end}", p.display())));
        let mut old: Vec<PathBuf> = [path, &dir.join(SIDE), &dir.join(NEW)].into_iter().flat_map(with).collect();
        old.extend(copies(dir));
        let mut left = Vec::new();
        for file in old {
            let gone = remove_inside(dir, &file);
            if gone.is_err() || file.symlink_metadata().is_ok() {
                let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                left.push(gone.err().map_or(format!("{name} is a link"), |e| format!("{name}: {e}")));
            }
        }
        let (mut fresh, _) = Store::connect(path)?;
        schema::migrate(&mut fresh, Some(path))?;
        *conn = fresh;
        ensure!(left.is_empty(), "{}", left.join(", "));
        Ok(())
    }
}
