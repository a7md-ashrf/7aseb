use rusqlite::{params, Connection};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::product::Product;
use crate::domain::treasury::{PurchaseSourceKind, TreasuryMethod};

#[allow(clippy::too_many_arguments)]
pub fn insert_purchase(
    conn: &Connection,
    total_cost_minor: i64,
    supplier_reference: Option<&str>,
    note: Option<&str>,
    actor_id: i64,
    shift_id: Option<i64>,
    key_id: Option<i64>,
    use_batch: Option<&str>,
    now: i64,
) -> AppResult<i64> {
    if total_cost_minor <= 0 {
        return Err(AppError::new("error.invalid_amount"));
    }
    conn.execute(
        "INSERT INTO stock_purchases(
            total_cost_minor, supplier_reference, note, actor_id, shift_id, key_id,
            use_batch, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            total_cost_minor,
            supplier_reference,
            note,
            actor_id,
            shift_id,
            key_id,
            use_batch,
            now
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

#[allow(clippy::too_many_arguments)]
pub fn insert_line(
    conn: &Connection,
    purchase_id: i64,
    product: &Product,
    quantity: i64,
    unit_cost_minor: i64,
    total_cost_minor: i64,
    stock_movement_id: i64,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO stock_purchase_lines(
            purchase_id, product_id, original_product_id, product_name_snapshot,
            product_sku_snapshot, quantity, unit_cost_minor, total_cost_minor,
            stock_movement_id
         ) VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            purchase_id,
            product.id,
            product.name,
            product.sku,
            quantity,
            unit_cost_minor,
            total_cost_minor,
            stock_movement_id
        ],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn insert_payment(
    conn: &Connection,
    purchase_id: i64,
    source_kind: PurchaseSourceKind,
    method: TreasuryMethod,
    amount_minor: i64,
    treasury_entry_id: Option<i64>,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO stock_purchase_payments(
            purchase_id, source_kind, method, amount_minor, treasury_entry_id
         ) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            purchase_id,
            source_kind.as_str(),
            method.as_str(),
            amount_minor,
            treasury_entry_id
        ],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn detail(
    conn: &Connection,
    purchase_id: i64,
) -> AppResult<crate::domain::treasury::PurchaseReceipt> {
    use crate::domain::treasury::{
        PurchaseReceipt, PurchaseReceiptLine, PurchaseReceiptPayment, PurchaseSourceKind,
        TreasuryMethod,
    };
    let (total, supplier, note, created_at): (i64, Option<String>, Option<String>, i64) = conn
        .query_row(
            "SELECT total_cost_minor, supplier_reference, note, created_at
             FROM stock_purchases WHERE id = ?1",
            [purchase_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .map_err(AppError::from)?;
    let mut line_stmt = conn
        .prepare(
            "SELECT product_name_snapshot, product_sku_snapshot, quantity,
                    unit_cost_minor, total_cost_minor
             FROM stock_purchase_lines WHERE purchase_id = ?1 ORDER BY id",
        )
        .map_err(AppError::from)?;
    let lines = line_stmt
        .query_map([purchase_id], |row| {
            Ok(PurchaseReceiptLine {
                product_name: row.get(0)?,
                product_sku: row.get(1)?,
                quantity: row.get(2)?,
                unit_cost_minor: row.get(3)?,
                total_cost_minor: row.get(4)?,
            })
        })
        .map_err(AppError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from)?;
    let mut pay_stmt = conn
        .prepare(
            "SELECT source_kind, method, amount_minor
             FROM stock_purchase_payments WHERE purchase_id = ?1 ORDER BY id",
        )
        .map_err(AppError::from)?;
    let payments = pay_stmt
        .query_map([purchase_id], |row| {
            let source: String = row.get(0)?;
            let method: String = row.get(1)?;
            Ok(PurchaseReceiptPayment {
                source_kind: PurchaseSourceKind::parse(&source).ok_or_else(|| {
                    rusqlite::Error::InvalidColumnType(0, source, rusqlite::types::Type::Text)
                })?,
                method: TreasuryMethod::parse(&method).ok_or_else(|| {
                    rusqlite::Error::InvalidColumnType(1, method, rusqlite::types::Type::Text)
                })?,
                amount_minor: row.get(2)?,
            })
        })
        .map_err(AppError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from)?;
    Ok(PurchaseReceipt {
        id: purchase_id,
        total_cost_minor: total,
        supplier_reference: supplier,
        note,
        created_at,
        lines,
        payments,
    })
}

pub fn payment_total(conn: &Connection, purchase_id: i64) -> AppResult<i64> {
    conn.query_row(
        "SELECT COALESCE(CAST(SUM(amount_minor) AS INTEGER), 0)
         FROM stock_purchase_payments WHERE purchase_id = ?1",
        [purchase_id],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}
