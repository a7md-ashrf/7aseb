use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MovementType {
    Initial,
    Sale,
    Return,
    Adjustment,
    Stocktake,
    Damage,
    Deletion,
}

impl MovementType {
    pub fn as_str(self) -> &'static str {
        match self {
            MovementType::Initial => "initial",
            MovementType::Sale => "sale",
            MovementType::Return => "return",
            MovementType::Adjustment => "adjustment",
            MovementType::Stocktake => "stocktake",
            MovementType::Damage => "damage",
            MovementType::Deletion => "deletion",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "sale" => MovementType::Sale,
            "return" => MovementType::Return,
            "adjustment" => MovementType::Adjustment,
            "stocktake" => MovementType::Stocktake,
            "damage" => MovementType::Damage,
            "deletion" => MovementType::Deletion,
            _ => MovementType::Initial,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StockMovement {
    pub id: i64,
    pub product_id: Option<i64>,
    pub original_product_id: i64,
    pub product_name: String,
    pub sku: String,
    pub delta: i64,
    pub balance_after: i64,
    pub movement_type: MovementType,
    pub sale_id: Option<i64>,
    pub return_id: Option<i64>,
    pub actor_id: i64,
    pub actor_name: String,
    pub reason: Option<String>,
    pub created_at: i64,
}

/// Write exactly one movement and update the cached product balance.
///
/// Must be called inside the caller's transaction. Returns the new balance.
#[allow(clippy::too_many_arguments)]
pub fn write_movement(
    conn: &Connection,
    product_id: i64,
    delta: i64,
    movement_type: MovementType,
    sale_id: Option<i64>,
    return_id: Option<i64>,
    actor_id: i64,
    reason: Option<&str>,
    now: i64,
) -> AppResult<i64> {
    if delta == 0 {
        return Err(AppError::new("error.stock_no_change"));
    }
    let current: i64 = conn
        .query_row(
            "SELECT stock_qty FROM products WHERE id = ?1",
            [product_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(AppError::from)?
        .ok_or_else(|| AppError::new("error.product_missing"))?;
    let new_balance = current
        .checked_add(delta)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    if new_balance < 0 {
        return Err(AppError::new("error.insufficient_stock"));
    }
    let changed = conn
        .execute(
            "UPDATE products SET stock_qty = ?1, updated_at = ?2 WHERE id = ?3",
            params![new_balance, now, product_id],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.product_missing"));
    }
    conn.execute(
        "INSERT INTO stock_movements(
            original_product_id, product_id, product_name_snapshot, product_sku_snapshot,
            delta, balance_after, movement_type, sale_id, return_id, actor_id, reason, created_at
         ) VALUES (?1, ?1,
             (SELECT name FROM products WHERE id = ?1),
             (SELECT sku FROM products WHERE id = ?1),
             ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            product_id,
            delta,
            new_balance,
            movement_type.as_str(),
            sale_id,
            return_id,
            actor_id,
            reason,
            now
        ],
    )
    .map_err(AppError::from)?;
    Ok(new_balance)
}

/// Sync the cached stock balance to an authoritative value without writing a
/// ledger movement. Only for ledger repair, where `stock_movements` is the
/// source of truth and the cache must be brought in line with it.
pub fn sync_cached_stock(
    conn: &Connection,
    product_id: i64,
    new_stock: i64,
    now: i64,
) -> AppResult<()> {
    let changed = conn
        .execute(
            "UPDATE products SET stock_qty = ?1, updated_at = ?2 WHERE id = ?3",
            params![new_stock, now, product_id],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.product_missing"));
    }
    Ok(())
}

fn map_movement(row: &rusqlite::Row<'_>) -> rusqlite::Result<StockMovement> {
    Ok(StockMovement {
        id: row.get(0)?,
        original_product_id: row.get(1)?,
        product_id: row.get(2)?,
        product_name: row.get(3)?,
        sku: row.get(4)?,
        delta: row.get(5)?,
        balance_after: row.get(6)?,
        movement_type: MovementType::parse(&row.get::<_, String>(7)?),
        sale_id: row.get(8)?,
        return_id: row.get(9)?,
        actor_id: row.get(10)?,
        actor_name: row.get(11)?,
        reason: row.get(12)?,
        created_at: row.get(13)?,
    })
}

const MOVEMENT_COLUMNS: &str = "m.id, m.original_product_id, m.product_id,
    m.product_name_snapshot, m.product_sku_snapshot, m.delta, m.balance_after,
    m.movement_type, m.sale_id, m.return_id, m.actor_id, u.display_name, m.reason, m.created_at";

pub fn list_for_product(
    conn: &Connection,
    product_id: i64,
    limit: i64,
) -> AppResult<Vec<StockMovement>> {
    let sql = format!(
        "SELECT {MOVEMENT_COLUMNS} FROM stock_movements m
         JOIN users u ON u.id = m.actor_id
         WHERE m.original_product_id = ?1 ORDER BY m.created_at DESC, m.id DESC LIMIT ?2"
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(params![product_id, limit.clamp(1, 1000)], map_movement)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn list_recent(conn: &Connection, limit: i64) -> AppResult<Vec<StockMovement>> {
    let sql = format!(
        "SELECT {MOVEMENT_COLUMNS} FROM stock_movements m
         JOIN users u ON u.id = m.actor_id
         ORDER BY m.created_at DESC, m.id DESC LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map([limit.clamp(1, 2000)], map_movement)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

#[derive(Debug, Clone, PartialEq)]
pub struct LedgerMismatch {
    pub product_id: i64,
    pub product_name: String,
    pub cached_stock: i64,
    pub ledger_sum: i64,
}

pub fn ledger_mismatches(conn: &Connection) -> AppResult<Vec<LedgerMismatch>> {
    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.name, p.stock_qty,
                    COALESCE((SELECT SUM(delta) FROM stock_movements m WHERE m.product_id = p.id), 0)
             FROM products p
             WHERE p.stock_qty <> COALESCE(
                 (SELECT SUM(delta) FROM stock_movements m WHERE m.product_id = p.id), 0)
             ORDER BY p.id",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(LedgerMismatch {
                product_id: row.get(0)?,
                product_name: row.get(1)?,
                cached_stock: row.get(2)?,
                ledger_sum: row.get(3)?,
            })
        })
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}
