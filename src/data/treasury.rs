use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::treasury::{TreasuryEntry, TreasuryEntryType, TreasuryMethod, TreasurySummary};

pub fn summary(conn: &Connection) -> AppResult<TreasurySummary> {
    let mut summary = TreasurySummary::default();
    let mut stmt = conn
        .prepare("SELECT method, balance_minor FROM treasury_accounts")
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(AppError::from)?;
    for row in rows {
        let (method, balance) = row.map_err(AppError::from)?;
        match TreasuryMethod::parse(&method) {
            Some(TreasuryMethod::Cash) => summary.cash_minor = balance,
            Some(TreasuryMethod::Card) => summary.card_minor = balance,
            Some(TreasuryMethod::Bank) => summary.bank_minor = balance,
            Some(TreasuryMethod::Wallet) => summary.wallet_minor = balance,
            None => return Err(AppError::new("error.database")),
        }
    }
    Ok(summary)
}

pub fn balance(conn: &Connection, method: TreasuryMethod) -> AppResult<i64> {
    conn.query_row(
        "SELECT balance_minor FROM treasury_accounts WHERE method = ?1",
        [method.as_str()],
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
    method: TreasuryMethod,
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
    let current = balance(conn, method)?;
    let after = current
        .checked_add(delta_minor)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    if after < 0 {
        return Err(AppError::new("error.insufficient_pos_funds"));
    }
    conn.execute(
        "UPDATE treasury_accounts SET balance_minor = ?1, updated_at = ?2 WHERE method = ?3",
        params![after, now, method.as_str()],
    )
    .map_err(AppError::from)?;
    conn.execute(
        "INSERT INTO treasury_ledger_entries(
            method, delta_minor, balance_after_minor, entry_type, shift_id, actor_id,
            sale_id, return_id, debt_entry_id, purchase_id, reason, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            method.as_str(),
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
         FROM treasury_ledger_entries WHERE shift_id = ?1 AND method = 'cash'",
        [shift_id],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}

pub fn shift_purchase_cash(conn: &Connection, shift_id: i64) -> AppResult<i64> {
    conn.query_row(
        "SELECT COALESCE(CAST(SUM(-delta_minor) AS INTEGER), 0)
         FROM treasury_ledger_entries
         WHERE shift_id = ?1 AND method = 'cash' AND entry_type = 'stock_purchase'",
        [shift_id],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}

pub fn list_entries(conn: &Connection, limit: i64) -> AppResult<Vec<TreasuryEntry>> {
    let mut sql = "SELECT id, method, delta_minor, balance_after_minor, entry_type,
                          shift_id, actor_id, reason, created_at
                   FROM treasury_ledger_entries ORDER BY created_at DESC, id DESC"
        .to_string();
    if limit > 0 {
        sql.push_str(" LIMIT ?1");
    }
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let map = |row: &rusqlite::Row<'_>| {
        let method_text: String = row.get(1)?;
        let type_text: String = row.get(4)?;
        let method = TreasuryMethod::parse(&method_text).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                1,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid treasury method",
                )),
            )
        })?;
        let entry_type = TreasuryEntryType::parse(&type_text).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                4,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid treasury entry type",
                )),
            )
        })?;
        Ok(TreasuryEntry {
            id: row.get(0)?,
            method,
            delta_minor: row.get(2)?,
            balance_after_minor: row.get(3)?,
            entry_type,
            shift_id: row.get(5)?,
            actor_id: row.get(6)?,
            reason: row.get(7)?,
            created_at: row.get(8)?,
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
