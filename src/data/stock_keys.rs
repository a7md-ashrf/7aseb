use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};

#[derive(Debug, Clone, PartialEq)]
pub struct StockAuthorizationKey {
    pub id: i64,
    pub public_selector: String,
    pub code_hash: String,
    pub cashier_id: i64,
    pub issued_by_user_id: i64,
    pub created_at: i64,
    pub expires_at: i64,
    pub used_at: Option<i64>,
    pub used_shift_id: Option<i64>,
    pub revoked_at: Option<i64>,
    pub revoked_by: Option<i64>,
    pub revoke_reason: Option<String>,
    pub used_lines: i64,
    pub used_quantity: i64,
    pub used_products: Option<String>,
    pub max_uses: i64,
    pub used_count: i64,
}

const COLUMNS: &str = "k.id, k.public_selector, k.code_hash, k.cashier_id, k.issued_by_user_id,
    k.created_at, k.expires_at, k.used_at, k.used_shift_id, k.revoked_at, k.revoked_by,
    k.revoke_reason,
    (SELECT COUNT(*) FROM stock_key_usage_lines u WHERE u.key_id = k.id),
    (SELECT COALESCE(SUM(u.quantity), 0) FROM stock_key_usage_lines u WHERE u.key_id = k.id),
    (SELECT GROUP_CONCAT(u.product_name_snapshot, ', ')
     FROM stock_key_usage_lines u WHERE u.key_id = k.id),
    k.max_uses, k.used_count";

fn map_key(row: &rusqlite::Row<'_>) -> rusqlite::Result<StockAuthorizationKey> {
    Ok(StockAuthorizationKey {
        id: row.get(0)?,
        public_selector: row.get(1)?,
        code_hash: row.get(2)?,
        cashier_id: row.get(3)?,
        issued_by_user_id: row.get(4)?,
        created_at: row.get(5)?,
        expires_at: row.get(6)?,
        used_at: row.get(7)?,
        used_shift_id: row.get(8)?,
        revoked_at: row.get(9)?,
        revoked_by: row.get(10)?,
        revoke_reason: row.get(11)?,
        used_lines: row.get(12)?,
        used_quantity: row.get(13)?,
        used_products: row.get(14)?,
        max_uses: row.get(15)?,
        used_count: row.get(16)?,
    })
}

pub fn find_by_selector(
    conn: &Connection,
    selector: &str,
) -> AppResult<Option<StockAuthorizationKey>> {
    let sql =
        format!("SELECT {COLUMNS} FROM stock_authorization_keys k WHERE k.public_selector = ?1");
    conn.query_row(&sql, [selector], map_key)
        .optional()
        .map_err(AppError::from)
}

pub fn find_by_id(conn: &Connection, id: i64) -> AppResult<Option<StockAuthorizationKey>> {
    let sql = format!("SELECT {COLUMNS} FROM stock_authorization_keys k WHERE k.id = ?1");
    conn.query_row(&sql, [id], map_key)
        .optional()
        .map_err(AppError::from)
}

#[allow(clippy::too_many_arguments)]
pub fn insert(
    conn: &Connection,
    selector: &str,
    code_hash: &str,
    cashier_id: i64,
    issued_by_user_id: i64,
    now: i64,
    expires_at: i64,
    max_uses: i64,
) -> AppResult<i64> {
    if expires_at <= now || max_uses <= 0 {
        return Err(AppError::new("error.stock_key_invalid"));
    }
    conn.execute(
        "INSERT INTO stock_authorization_keys(
            public_selector, code_hash, cashier_id, issued_by_user_id, created_at, expires_at,
            max_uses
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            selector,
            code_hash,
            cashier_id,
            issued_by_user_id,
            now,
            expires_at,
            max_uses
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn consume(conn: &Connection, key_id: i64, now: i64, shift_id: i64) -> AppResult<()> {
    let changed = conn
        .execute(
            "UPDATE stock_authorization_keys
             SET used_count = used_count + 1,
                 used_at = CASE WHEN used_count + 1 >= max_uses THEN ?1 ELSE used_at END,
                 used_shift_id = CASE WHEN used_count + 1 >= max_uses THEN ?2 ELSE used_shift_id END
             WHERE id = ?3 AND used_at IS NULL AND revoked_at IS NULL
               AND (SELECT COUNT(DISTINCT use_batch) FROM stock_key_usage_lines u
                    WHERE u.key_id = stock_authorization_keys.id) <= max_uses",
            params![now, shift_id, key_id],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.stock_key_used"));
    }
    Ok(())
}

pub fn revoke(conn: &Connection, key_id: i64, actor_id: i64, now: i64) -> AppResult<()> {
    let changed = conn
        .execute(
            "UPDATE stock_authorization_keys SET revoked_at = ?1, revoked_by = ?2,
             revoke_reason = 'Revoked by administrator'
             WHERE id = ?3 AND used_at IS NULL AND revoked_at IS NULL",
            params![now, actor_id, key_id],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.stock_key_revoked"));
    }
    Ok(())
}

pub fn list(conn: &Connection, limit: i64) -> AppResult<Vec<StockAuthorizationKey>> {
    let mut sql = format!(
        "SELECT {COLUMNS} FROM stock_authorization_keys k
         ORDER BY k.created_at DESC, k.id DESC"
    );
    if limit > 0 {
        sql.push_str(" LIMIT ?1");
    }
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = if limit > 0 {
        stmt.query_map([limit.clamp(1, 2000)], map_key)
    } else {
        stmt.query_map([], map_key)
    }
    .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

#[allow(clippy::too_many_arguments)]
pub fn insert_usage_line(
    conn: &Connection,
    key_id: i64,
    stock_movement_id: i64,
    product_id: i64,
    product_name: &str,
    product_sku: &str,
    quantity: i64,
    balance_before: i64,
    balance_after: i64,
    use_batch: &str,
    now: i64,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO stock_key_usage_lines(
            key_id, stock_movement_id, product_id, original_product_id,
            product_name_snapshot, product_sku_snapshot, quantity,
            balance_before, balance_after, created_at, use_batch
         ) VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            key_id,
            stock_movement_id,
            product_id,
            product_name,
            product_sku,
            quantity,
            balance_before,
            balance_after,
            now,
            use_batch
        ],
    )
    .map_err(AppError::from)?;
    Ok(())
}
