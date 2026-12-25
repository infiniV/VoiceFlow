use rusqlite::Row;
use rusqlite::types::Type;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub fn enc<T: Serialize + ?Sized>(v: &T) -> rusqlite::Result<String> {
    serde_json::to_string(v).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
}

pub fn dec<T: DeserializeOwned>(row: &Row<'_>, idx: usize) -> rusqlite::Result<T> {
    let text: String = row.get(idx)?;
    serde_json::from_str(&text).map_err(|e| rusqlite::Error::FromSqlConversionFailure(idx, Type::Text, Box::new(e)))
}

/// Like [`dec`], for a row that holds what the user said: a value this build does not know becomes `other`, and the row
/// stays visible.
pub fn dec_or<T: DeserializeOwned>(row: &Row<'_>, idx: usize, other: T) -> rusqlite::Result<T> {
    let text: String = row.get(idx)?;
    Ok(serde_json::from_str(&text).unwrap_or(other))
}

/// The rows this build understands. One with an unknown value is left out and stays in the database.
pub fn known<T>(rows: impl Iterator<Item = rusqlite::Result<T>>) -> rusqlite::Result<Vec<T>> {
    let mut out = Vec::new();
    for row in rows {
        match row {
            // Without the reason, which quotes the value.
            Err(rusqlite::Error::FromSqlConversionFailure(column, ..)) => {
                log::warn!("a row is left out: its column {column} can't be read")
            }
            row => out.push(row?),
        }
    }
    Ok(out)
}

pub fn u64_col(row: &Row<'_>, idx: usize) -> rusqlite::Result<u64> {
    Ok(row.get::<_, Option<i64>>(idx)?.unwrap_or(0).max(0) as u64)
}

pub fn opt_u64_col(row: &Row<'_>, idx: usize) -> rusqlite::Result<Option<u64>> {
    Ok(row.get::<_, Option<i64>>(idx)?.map(|v| v.max(0) as u64))
}

pub fn path_text(p: &std::path::Path) -> String {
    p.to_string_lossy().into_owned()
}
