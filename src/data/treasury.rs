use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::treasury::{TreasuryEntry, TreasuryEntryType};

pub fn balance(conn: &Connection) -> AppResult<i64> {
    conn.query_row(
        "SELECT balance_minor FROM treasury_balance WHERE singleton = 1",
        [],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}

pub fn initialized(conn: &Connection) -> AppResult<bool> {
    Ok(conn
        .query_row(
            "SELECT value FROM app_meta WHERE key = 'treasury_initialized'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(AppError::from)?
        .as_deref()
        == Some("1"))
}

pub fn mark_initialized(conn: &Connection) -> AppResult<()> {
    conn.execute(
        "INSERT INTO app_meta(key, value) VALUES ('treasury_initialized', '1')
         ON CONFLICT(key) DO UPDATE SET value = '1'",
        [],
    )
    .map_err(AppError::from)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn post(
    conn: &Connection,
    delta_minor: i64,
    entry_type: TreasuryEntryType,
    shift_id: Option<i64>,
    actor_id: Option<i64>,
    sale_id: Option<i64>,
    return_id: Option<i64>,
    debt_entry_id: Option<i64>,
    purchase_id: Option<i64>,
    reason: Option<&str>,
    now: i64,
) -> AppResult<i64> {
    if delta_minor == 0 {
        return Err(AppError::new("error.treasury_no_change"));
    }
    let current = balance(conn)?;
    let after = current
        .checked_add(delta_minor)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    if after < 0 {
        return Err(AppError::new("error.insufficient_pos_funds"));
    }
    conn.execute(
        "UPDATE treasury_balance SET balance_minor = ?1, updated_at = ?2 WHERE singleton = 1",
        params![after, now],
    )
    .map_err(AppError::from)?;
    conn.execute(
        "INSERT INTO treasury_ledger_entries(
            delta_minor, balance_after_minor, entry_type, shift_id, actor_id,
            sale_id, return_id, debt_entry_id, purchase_id, reason, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            delta_minor,
            after,
            entry_type.as_str(),
            shift_id,
            actor_id,
            sale_id,
            return_id,
            debt_entry_id,
            purchase_id,
            reason,
            now
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn shift_cash_delta(conn: &Connection, shift_id: i64) -> AppResult<i64> {
    conn.query_row(
        "SELECT COALESCE(CAST(SUM(delta_minor) AS INTEGER), 0)
         FROM treasury_ledger_entries WHERE shift_id = ?1",
        [shift_id],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}

pub fn shift_purchase_cash(conn: &Connection, shift_id: i64) -> AppResult<i64> {
    conn.query_row(
        "SELECT COALESCE(CAST(SUM(-delta_minor) AS INTEGER), 0)
         FROM treasury_ledger_entries
         WHERE shift_id = ?1 AND entry_type = 'stock_purchase'",
        [shift_id],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}

pub fn list_entries(conn: &Connection, limit: i64) -> AppResult<Vec<TreasuryEntry>> {
    let mut sql = "SELECT id, delta_minor, balance_after_minor, entry_type,
                          shift_id, actor_id, reason, created_at
                   FROM treasury_ledger_entries ORDER BY created_at DESC, id DESC"
        .to_string();
    if limit > 0 {
        sql.push_str(" LIMIT ?1");
    }
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let map = |row: &rusqlite::Row<'_>| {
        let type_text: String = row.get(3)?;
        let entry_type = TreasuryEntryType::parse(&type_text).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                3,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid treasury entry type",
                )),
            )
        })?;
        Ok(TreasuryEntry {
            id: row.get(0)?,
            delta_minor: row.get(1)?,
            balance_after_minor: row.get(2)?,
            entry_type,
            shift_id: row.get(4)?,
            actor_id: row.get(5)?,
            reason: row.get(6)?,
            created_at: row.get(7)?,
        })
    };
    let rows = if limit > 0 {
        stmt.query_map([limit.clamp(1, 5000)], map)
    } else {
        stmt.query_map([], map)
    }
    .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}
