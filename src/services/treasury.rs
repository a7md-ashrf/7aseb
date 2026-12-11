use crate::data::db::Db;
use crate::data::{audit, treasury};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::treasury::{TreasuryEntry, TreasuryEntryType};
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;

pub fn summary(actor: &Actor, db: &Db) -> AppResult<crate::domain::treasury::TreasurySummary> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    Ok(crate::domain::treasury::TreasurySummary {
        total_minor: treasury::balance(&conn)?,
    })
}

pub fn initialize(actor: &Actor, db: &Db, amount_minor: i64) -> AppResult<()> {
    if amount_minor < 0 {
        return Err(AppError::new("error.negative_value"));
    }
    let now = now_ms();
    db.txn(|tx| {
        crate::services::users::require_admin(tx, actor)?;
        if treasury::initialized(tx)? {
            return Err(AppError::new("error.already_initialized"));
        }
        if amount_minor > 0 {
            treasury::post(
                tx,
                amount_minor,
                TreasuryEntryType::Initial,
                actor.shift_id,
                Some(actor.user_id),
                None,
                None,
                None,
                None,
                Some("Initial POS treasury"),
                now,
            )?;
        }
        treasury::mark_initialized(tx)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "treasury_initialized",
            "treasury",
            None,
            Some(serde_json::json!({"amount_minor": amount_minor})),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })
}

fn change(actor: &Actor, db: &Db, amount_minor: i64, deposit: bool, reason: &str) -> AppResult<()> {
    if amount_minor <= 0 {
        return Err(AppError::new("error.invalid_amount"));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(AppError::new("error.reason_required"));
    }
    let now = now_ms();
    db.txn(|tx| {
        crate::services::users::require_admin(tx, actor)?;
        let delta = if deposit { amount_minor } else { -amount_minor };
        treasury::post(
            tx,
            delta,
            if deposit {
                TreasuryEntryType::AdminDeposit
            } else {
                TreasuryEntryType::AdminWithdrawal
            },
            actor.shift_id,
            Some(actor.user_id),
            None,
            None,
            None,
            None,
            Some(reason),
            now,
        )?;
        audit::log(
            tx,
            Some(actor.user_id),
            if deposit {
                "treasury_deposit"
            } else {
                "treasury_withdrawal"
            },
            "treasury",
            None,
            Some(serde_json::json!({"amount_minor": amount_minor, "reason": reason})),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })
}

pub fn deposit(actor: &Actor, db: &Db, amount_minor: i64, reason: &str) -> AppResult<()> {
    change(actor, db, amount_minor, true, reason)
}

pub fn withdraw(actor: &Actor, db: &Db, amount_minor: i64, reason: &str) -> AppResult<()> {
    change(actor, db, amount_minor, false, reason)
}

pub fn ledger(actor: &Actor, db: &Db, limit: i64) -> AppResult<Vec<TreasuryEntry>> {
    crate::services::users::require_admin_db(db, actor)?;
    let conn = db.lock()?;
    treasury::list_entries(&conn, limit)
}
