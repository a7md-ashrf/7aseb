use crate::data::db::Db;
use crate::data::stock::{MovementType, StockMovement};
use crate::data::{audit, products, stock};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::product::Product;
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;

pub fn adjust(
    actor: &Actor,
    db: &Db,
    product_id: i64,
    delta: i64,
    reason: &str,
    movement_type: MovementType,
) -> AppResult<Product> {
    actor.require_admin()?;
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::new("error.reason_required"));
    }
    if delta == 0 {
        return Err(AppError::new("error.stock_no_change"));
    }
    let now = now_ms();
    db.txn(|tx| {
        let product = products::find(tx, product_id)?
            .ok_or_else(|| AppError::new("error.product_missing"))?;
        let new_balance = stock::write_movement(
            tx,
            product_id,
            delta,
            movement_type,
            None,
            None,
            actor.user_id,
            Some(reason),
            now,
        )?;
        audit::log(
            tx,
            Some(actor.user_id),
            match movement_type {
                MovementType::Stocktake => "stocktake",
                MovementType::Damage => "damage_writeoff",
                _ => "stock_adjusted",
            },
            "product",
            Some(&product_id.to_string()),
            Some(serde_json::json!({
                "sku": product.sku,
                "name": product.name,
                "old_stock": product.stock_qty,
                "delta": delta,
                "new_stock": new_balance,
                "reason": reason,
                "movement_type": movement_type.as_str()
            })),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })?;
    crate::services::catalog::find_product(db, product_id)
}

pub fn set_stock(
    actor: &Actor,
    db: &Db,
    product_id: i64,
    new_stock: i64,
    reason: &str,
    stocktake: bool,
) -> AppResult<Product> {
    actor.require_admin()?;
    if new_stock < 0 {
        return Err(AppError::new("error.negative_value"));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::new("error.reason_required"));
    }
    let now = now_ms();
    db.txn(|tx| {
        let product = products::find(tx, product_id)?
            .ok_or_else(|| AppError::new("error.product_missing"))?;
        let delta = new_stock - product.stock_qty;
        if delta == 0 {
            return Err(AppError::new("error.stock_no_change"));
        }
        let movement_type = if stocktake {
            MovementType::Stocktake
        } else {
            MovementType::Adjustment
        };
        let new_balance = stock::write_movement(
            tx,
            product_id,
            delta,
            movement_type,
            None,
            None,
            actor.user_id,
            Some(reason),
            now,
        )?;
        audit::log(
            tx,
            Some(actor.user_id),
            if stocktake { "stocktake" } else { "stock_set" },
            "product",
            Some(&product_id.to_string()),
            Some(serde_json::json!({
                "sku": product.sku,
                "name": product.name,
                "old_stock": product.stock_qty,
                "counted": new_stock,
                "variance": delta,
                "new_stock": new_balance,
                "reason": reason
            })),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })?;
    crate::services::catalog::find_product(db, product_id)
}

pub fn damage(
    actor: &Actor,
    db: &Db,
    product_id: i64,
    qty: i64,
    reason: &str,
) -> AppResult<Product> {
    if qty <= 0 {
        return Err(AppError::new("error.quantity_positive"));
    }
    adjust(actor, db, product_id, -qty, reason, MovementType::Damage)
}

pub fn history_for_product(
    actor: &Actor,
    db: &Db,
    product_id: i64,
    limit: i64,
) -> AppResult<Vec<StockMovement>> {
    actor.require_admin()?;
    let conn = db.lock()?;
    stock::list_for_product(&conn, product_id, limit)
}

pub fn recent_movements(actor: &Actor, db: &Db, limit: i64) -> AppResult<Vec<StockMovement>> {
    actor.require_admin()?;
    let conn = db.lock()?;
    stock::list_recent(&conn, limit)
}

pub fn reconciliation(actor: &Actor, db: &Db) -> AppResult<Vec<stock::LedgerMismatch>> {
    actor.require_admin()?;
    let conn = db.lock()?;
    let mismatches = stock::ledger_mismatches(&conn)?;
    let now = now_ms();
    for mismatch in &mismatches {
        audit::log(
            &conn,
            Some(actor.user_id),
            "ledger_mismatch",
            "product",
            Some(&mismatch.product_id.to_string()),
            Some(serde_json::json!({
                "name": mismatch.product_name,
                "cached_stock": mismatch.cached_stock,
                "ledger_sum": mismatch.ledger_sum
            })),
            actor.shift_id,
            now,
        )?;
    }
    Ok(mismatches)
}

pub fn repair_reconciliation(actor: &Actor, db: &Db) -> AppResult<usize> {
    actor.require_admin()?;
    let now = now_ms();
    db.txn(|tx| {
        let mismatches = stock::ledger_mismatches(tx)?;
        for mismatch in &mismatches {
            let delta = mismatch.ledger_sum - mismatch.cached_stock;
            if delta != 0 {
                stock::write_movement(
                    tx,
                    mismatch.product_id,
                    delta,
                    MovementType::Adjustment,
                    None,
                    None,
                    actor.user_id,
                    Some("تسوية تلقائية لمطابقة سجل المخزون"),
                    now,
                )?;
            }
            audit::log(
                tx,
                Some(actor.user_id),
                "ledger_repaired",
                "product",
                Some(&mismatch.product_id.to_string()),
                Some(serde_json::json!({
                    "cached_stock": mismatch.cached_stock,
                    "ledger_sum": mismatch.ledger_sum
                })),
                actor.shift_id,
                now,
            )?;
        }
        Ok(mismatches.len())
    })
}

pub fn valuation(actor: &Actor, db: &Db) -> AppResult<(i64, i64, i64)> {
    actor.require_admin()?;
    let conn = db.lock()?;
    products::valuation(&conn)
}
