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
    crate::services::users::require_active_user(db, actor)?;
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
    crate::services::users::require_active_user(db, actor)?;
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
        let delta = new_stock
            .checked_sub(product.stock_qty)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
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
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    stock::list_for_product(&conn, product_id, limit)
}

pub fn reconciliation(actor: &Actor, db: &Db) -> AppResult<Vec<stock::LedgerMismatch>> {
    crate::services::users::require_active_user(db, actor)?;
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
    crate::services::users::require_active_user(db, actor)?;
    let now = now_ms();
    db.txn(|tx| {
        let mismatches = stock::ledger_mismatches(tx)?;
        for mismatch in &mismatches {
            if mismatch.ledger_sum >= 0 {
                // The append-only ledger is authoritative: sync the cache to it
                // without inserting a new movement (which would shift the sum).
                stock::sync_cached_stock(tx, mismatch.product_id, mismatch.ledger_sum, now)?;
            } else {
                // Negative ledger: clamp stock to zero and compensate the ledger
                // back to zero with a single balancing movement.
                let balancing_delta = mismatch
                    .ledger_sum
                    .checked_neg()
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
                stock::sync_cached_stock(tx, mismatch.product_id, 0, now)?;
                tx.execute(
                    "INSERT INTO stock_movements(
                        product_id, delta, balance_after, movement_type, sale_id, return_id,
                        actor_id, reason, created_at
                     ) VALUES (?1, ?2, 0, 'adjustment', NULL, NULL, ?3, ?4, ?5)",
                    rusqlite::params![
                        mismatch.product_id,
                        balancing_delta,
                        actor.user_id,
                        "تسوية تلقائية لمطابقة سجل المخزون",
                        now
                    ],
                )
                .map_err(AppError::from)?;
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
