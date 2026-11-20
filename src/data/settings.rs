use std::collections::BTreeMap;

use rusqlite::{params, Connection};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::settings::Settings;

pub fn all(conn: &Connection) -> AppResult<BTreeMap<String, String>> {
    let mut stmt = conn
        .prepare("SELECT key, value FROM settings")
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(AppError::from)?;
    let mut map = BTreeMap::new();
    for row in rows {
        let (k, v) = row.map_err(AppError::from)?;
        map.insert(k, v);
    }
    Ok(map)
}

pub fn load(conn: &Connection) -> AppResult<Settings> {
    Ok(Settings::from_map(&all(conn)?))
}

pub fn upsert(
    conn: &Connection,
    key: &str,
    value: &str,
    updated_by: Option<i64>,
    now: i64,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings(key, value, updated_at, updated_by)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(key) DO UPDATE SET
            value = excluded.value, updated_at = excluded.updated_at,
            updated_by = excluded.updated_by",
        params![key, value, now, updated_by],
    )
    .map_err(AppError::from)?;
    Ok(())
}
