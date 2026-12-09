use crate::data::db::Db;
use crate::data::{audit, products, stock, stock_keys, users};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::product::Product;
use crate::domain::user::{Actor, Role};
use crate::platform::clock::now_ms;
use crate::services::password::{normalize_recovery_code, recovery_code, PasswordHasher};

#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedStockKey {
    pub id: i64,
    pub code: String,
}

fn selector_for(code: &str) -> String {
    normalize_recovery_code(code).chars().take(12).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn generate(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    current_password: &str,
    cashier_id: i64,
    product_id: i64,
    max_quantity: i64,
    expires_at: i64,
    batch_count: usize,
) -> AppResult<Vec<GeneratedStockKey>> {
    if max_quantity <= 0 || batch_count == 0 || batch_count > 50 || expires_at <= now_ms() {
        return Err(AppError::new("error.stock_key_invalid"));
    }
    crate::services::auth::require_current_password(db, hasher, actor.user_id, current_password)?;
    let now = now_ms();
    let mut candidates = Vec::new();
    for _ in 0..batch_count {
        let code = format!("STK-{}", recovery_code());
        let selector = selector_for(&code);
        let hash = hasher.hash(&normalize_recovery_code(&code))?;
        candidates.push((code, selector, hash));
    }
    db.txn(|tx| {
        crate::services::users::require_admin(tx, actor)?;
        let cashier = users::find_by_id(tx, cashier_id)?
            .ok_or_else(|| AppError::new("error.user_missing"))?;
        if !cashier.is_active || cashier.role != Role::Cashier {
            return Err(AppError::new("error.stock_key_wrong_user"));
        }
        let product = products::find(tx, product_id)?
            .ok_or_else(|| AppError::new("error.product_missing"))?;
        let mut generated = Vec::new();
        for (code, selector, hash) in candidates {
            if stock_keys::find_by_selector(tx, &selector)?.is_some() {
                return Err(AppError::new("error.stock_key_invalid"));
            }
            let id = stock_keys::insert(
                tx,
                &selector,
                &hash,
                cashier_id,
                actor.user_id,
                product_id,
                &product.name,
                &product.sku,
                max_quantity,
                now,
                expires_at,
            )?;
            audit::log(
                tx,
                Some(actor.user_id),
                "stock_key_generated",
                "stock_authorization_key",
                Some(&id.to_string()),
                Some(serde_json::json!({
                    "cashier_id": cashier_id,
                    "cashier": cashier.display_name,
                    "product_id": product_id,
                    "sku": product.sku,
                    "max_quantity": max_quantity,
                    "expires_at": expires_at
                })),
                actor.shift_id,
                now,
            )?;
            generated.push(GeneratedStockKey { id, code });
        }
        Ok(generated)
    })
}

pub fn consume(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    code: &str,
    quantity: i64,
    reason: &str,
) -> AppResult<Product> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::new("error.reason_required"));
    }
    if quantity <= 0 {
        return Err(AppError::new("error.quantity_positive"));
    }
    let now = now_ms();
    let selector = selector_for(code);
    let candidate = {
        let conn = db.lock()?;
        stock_keys::find_by_selector(&conn, &selector)?
    };
    let canonical = normalize_recovery_code(code);
    let valid = match &candidate {
        Some(key) => hasher.verify(&canonical, &key.code_hash),
        None => false,
    };
    if !valid {
        let conn = db.lock()?;
        let scope = format!("stock_key:{}", actor.user_id);
        let _ = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
        return Err(AppError::new("error.stock_key_invalid"));
    }
    let candidate = candidate.ok_or_else(|| AppError::new("error.stock_key_invalid"))?;
    let key_id = db.txn(|tx| {
        crate::services::users::require_role(tx, actor, Role::Cashier)?;
        let open = crate::data::shifts::current_open(tx)?
            .ok_or_else(|| AppError::new("error.no_active_shift"))?;
        let shift_id = actor.require_shift()?;
        if open.id != shift_id || open.user_id != actor.user_id {
            return Err(AppError::new("error.shift_mismatch"));
        }
        let key = stock_keys::find_by_id(tx, candidate.id)?
            .ok_or_else(|| AppError::new("error.stock_key_invalid"))?;
        if key.code_hash != candidate.code_hash || key.cashier_id != actor.user_id {
            return Err(AppError::new("error.stock_key_wrong_user"));
        }
        if key.used_at.is_some() {
            return Err(AppError::new("error.stock_key_used"));
        }
        if key.revoked_at.is_some() {
            return Err(AppError::new("error.stock_key_revoked"));
        }
        if now >= key.expires_at {
            return Err(AppError::new("error.stock_key_expired"));
        }
        if quantity > key.max_quantity {
            return Err(AppError::new("error.stock_key_quantity_exceeded"));
        }
        let product = products::find(tx, key.original_product_id)?
            .ok_or_else(|| AppError::new("error.product_deleted"))?;
        let new_balance = stock::write_movement(
            tx,
            key.original_product_id,
            quantity,
            stock::MovementType::Adjustment,
            None,
            None,
            actor.user_id,
            Some(reason),
            now,
        )?;
        let movement_id: i64 = tx
            .query_row("SELECT last_insert_rowid()", [], |row| row.get(0))
            .map_err(AppError::from)?;
        stock_keys::consume(tx, key.id, now, shift_id, movement_id)?;
        users::reset_throttle(tx, &format!("stock_key:{}", actor.user_id))?;
        audit::log(
            tx,
            Some(actor.user_id),
            "stock_key_used",
            "stock_authorization_key",
            Some(&key.id.to_string()),
            Some(serde_json::json!({
                "product_id": key.original_product_id,
                "sku": key.product_sku_snapshot,
                "quantity": quantity,
                "max_quantity": key.max_quantity,
                "old_stock": product.stock_qty,
                "new_stock": new_balance,
                "stock_movement_id": movement_id,
                "shift_id": shift_id,
                "reason": reason
            })),
            actor.shift_id,
            now,
        )?;
        Ok(key.original_product_id)
    })?;
    crate::services::catalog::find_product(db, key_id)
}

pub fn list(
    actor: &Actor,
    db: &Db,
    limit: i64,
) -> AppResult<Vec<stock_keys::StockAuthorizationKey>> {
    crate::services::users::require_admin_db(db, actor)?;
    let conn = db.lock()?;
    stock_keys::list(&conn, limit)
}

pub fn revoke(actor: &Actor, db: &Db, key_id: i64) -> AppResult<()> {
    let now = now_ms();
    db.txn(|tx| {
        crate::services::users::require_admin(tx, actor)?;
        stock_keys::revoke(tx, key_id, actor.user_id, now)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "stock_key_revoked",
            "stock_authorization_key",
            Some(&key_id.to_string()),
            None,
            actor.shift_id,
            now,
        )
    })
}
