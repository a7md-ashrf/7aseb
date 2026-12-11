use crate::data::db::Db;
use crate::data::{audit, stock_keys, users};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::treasury::{PurchaseLineInput, PurchasePayment, PurchaseSourceKind};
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
    expires_at: i64,
    max_uses: i64,
    batch_count: usize,
) -> AppResult<Vec<GeneratedStockKey>> {
    if batch_count == 0 || batch_count > 50 || expires_at <= now_ms() || max_uses <= 0 {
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
                now,
                expires_at,
                max_uses,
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
                    "expires_at": expires_at,
                    "max_uses": max_uses
                })),
                actor.shift_id,
                now,
            )?;
            generated.push(GeneratedStockKey { id, code });
        }
        Ok(generated)
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct StockKeyConsumption {
    pub key_id: i64,
    pub purchase_id: i64,
    pub total_quantity: i64,
    pub lines: Vec<(String, i64)>,
}

pub fn consume(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    code: &str,
    reason: &str,
    lines: &[PurchaseLineInput],
    payments: &[PurchasePayment],
) -> AppResult<StockKeyConsumption> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::new("error.reason_required"));
    }
    if lines.is_empty() || payments.is_empty() {
        return Err(AppError::new("error.purchase_invalid"));
    }
    if payments
        .iter()
        .any(|payment| payment.source_kind != PurchaseSourceKind::PosComponent)
    {
        return Err(AppError::new("error.purchase_invalid"));
    }
    let now = now_ms();
    let selector = selector_for(code);
    let scope = format!("stock_key:{}", actor.user_id);
    let candidate = {
        let conn = db.lock()?;
        if users::is_locked(&conn, &scope, now)? {
            return Err(AppError::new("auth.locked"));
        }
        stock_keys::find_by_selector(&conn, &selector)?
    };
    let canonical = normalize_recovery_code(code);
    let valid = match &candidate {
        Some(key) => hasher.verify(&canonical, &key.code_hash),
        None => false,
    };
    if !valid {
        let conn = db.lock()?;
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
        let use_batch = format!("key-{}-use-{}", key.id, key.used_count + 1);
        let recorded = crate::services::purchases::record_purchase(
            tx,
            actor,
            Some(shift_id),
            lines,
            payments,
            None,
            Some(reason),
            Some(key.id),
            Some(&use_batch),
            true,
            now,
        )?;
        let mut summary_lines = Vec::new();
        let mut total_quantity = 0i64;
        for line in &recorded.lines {
            stock_keys::insert_usage_line(
                tx,
                key.id,
                line.stock_movement_id,
                line.product_id,
                &line.product_name,
                &line.product_sku,
                line.quantity,
                line.balance_before,
                line.balance_after,
                &use_batch,
                now,
            )?;
            total_quantity = total_quantity
                .checked_add(line.quantity)
                .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
            summary_lines.push((line.product_name.clone(), line.quantity));
        }
        stock_keys::consume(tx, key.id, now, shift_id)?;
        users::reset_throttle(tx, &format!("stock_key:{}", actor.user_id))?;
        audit::log(
            tx,
            Some(actor.user_id),
            "stock_key_used",
            "stock_authorization_key",
            Some(&key.id.to_string()),
            Some(serde_json::json!({
                "lines": summary_lines.clone(),
                "total_quantity": total_quantity,
                "shift_id": shift_id,
                "reason": reason
            })),
            actor.shift_id,
            now,
        )?;
        Ok(StockKeyConsumption {
            key_id: key.id,
            purchase_id: recorded.purchase_id,
            total_quantity,
            lines: summary_lines,
        })
    })?;
    Ok(key_id)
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
