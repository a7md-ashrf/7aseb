use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};

#[derive(Debug, Clone, PartialEq)]
pub struct StockAuthorizationKey {
    pub id: i64,
    pub public_selector: String,
    pub code_hash: String,
    pub cashier_id: i64,
    pub issued_by_user_id: i64,
    pub product_id: Option<i64>,
    pub original_product_id: i64,
    pub product_name_snapshot: String,
    pub product_sku_snapshot: String,
    pub max_quantity: i64,
    pub created_at: i64,
    pub expires_at: i64,
    pub used_at: Option<i64>,
    pub used_shift_id: Option<i64>,
    pub used_stock_movement_id: Option<i64>,
    pub revoked_at: Option<i64>,
    pub revoked_by: Option<i64>,
    pub revoke_reason: Option<String>,
}

const COLUMNS: &str = "id, public_selector, code_hash, cashier_id, issued_by_user_id,
    product_id, original_product_id, product_name_snapshot, product_sku_snapshot,
    max_quantity, created_at, expires_at, used_at, used_shift_id, used_stock_movement_id,
    revoked_at, revoked_by, revoke_reason";

fn map_key(row: &rusqlite::Row<'_>) -> rusqlite::Result<StockAuthorizationKey> {
    Ok(StockAuthorizationKey {
        id: row.get(0)?,
        public_selector: row.get(1)?,
        code_hash: row.get(2)?,
        cashier_id: row.get(3)?,
        issued_by_user_id: row.get(4)?,
        product_id: row.get(5)?,
        original_product_id: row.get(6)?,
        product_name_snapshot: row.get(7)?,
        product_sku_snapshot: row.get(8)?,
        max_quantity: row.get(9)?,
        created_at: row.get(10)?,
        expires_at: row.get(11)?,
        used_at: row.get(12)?,
        used_shift_id: row.get(13)?,
        used_stock_movement_id: row.get(14)?,
        revoked_at: row.get(15)?,
        revoked_by: row.get(16)?,
        revoke_reason: row.get(17)?,
    })
}

pub fn find_by_selector(
    conn: &Connection,
    selector: &str,
) -> AppResult<Option<StockAuthorizationKey>> {
    let sql = format!("SELECT {COLUMNS} FROM stock_authorization_keys WHERE public_selector = ?1");
    conn.query_row(&sql, [selector], map_key)
        .optional()
        .map_err(AppError::from)
}

pub fn find_by_id(conn: &Connection, id: i64) -> AppResult<Option<StockAuthorizationKey>> {
    let sql = format!("SELECT {COLUMNS} FROM stock_authorization_keys WHERE id = ?1");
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
    product_id: i64,
    product_name: &str,
    product_sku: &str,
    max_quantity: i64,
    now: i64,
    expires_at: i64,
) -> AppResult<i64> {
    if max_quantity <= 0 || expires_at <= now {
        return Err(AppError::new("error.stock_key_invalid"));
    }
    conn.execute(
        "INSERT INTO stock_authorization_keys(
            public_selector, code_hash, cashier_id, issued_by_user_id,
            product_id, original_product_id, product_name_snapshot, product_sku_snapshot,
            max_quantity, created_at, expires_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            selector,
            code_hash,
            cashier_id,
            issued_by_user_id,
            product_id,
            product_name,
            product_sku,
            max_quantity,
            now,
            expires_at
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn consume(
    conn: &Connection,
    key_id: i64,
    now: i64,
    shift_id: i64,
    stock_movement_id: i64,
) -> AppResult<()> {
    let changed = conn
        .execute(
            "UPDATE stock_authorization_keys
             SET used_at = ?1, used_shift_id = ?2, used_stock_movement_id = ?3
             WHERE id = ?4 AND used_at IS NULL AND revoked_at IS NULL",
            params![now, shift_id, stock_movement_id, key_id],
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

pub fn revoke_for_product(
    conn: &Connection,
    product_id: i64,
    actor_id: i64,
    now: i64,
) -> AppResult<usize> {
    let changed = conn
        .execute(
            "UPDATE stock_authorization_keys SET revoked_at = ?1, revoked_by = ?2,
             revoke_reason = 'Product deleted'
             WHERE original_product_id = ?3 AND used_at IS NULL AND revoked_at IS NULL",
            params![now, actor_id, product_id],
        )
        .map_err(AppError::from)?;
    Ok(changed)
}

pub fn list(conn: &Connection, limit: i64) -> AppResult<Vec<StockAuthorizationKey>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM stock_authorization_keys
         ORDER BY created_at DESC, id DESC LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map([limit.clamp(1, 2000)], map_key)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}
