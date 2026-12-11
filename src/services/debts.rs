use rusqlite::Transaction;

use crate::data::db::Db;
use crate::data::{audit, debts, returns as returns_repo, users};
use crate::domain::debt::{DebtCustomer, DebtDetail, DebtEntryType, DebtFilter, DebtSummary};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::returns::ReturnSettlementKind;
use crate::domain::sale::{CreditSaleRequest, PaymentMethod};
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;

pub fn customers(actor: &Actor, db: &Db, query: &str) -> AppResult<Vec<DebtCustomer>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    debts::list_customers(&conn, query)
}

/// Minimal active-user directory for debtor selection. Full user management
/// remains admin-only; both roles may select a debtor.
pub fn debtor_users(actor: &Actor, db: &Db) -> AppResult<Vec<(i64, String)>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    users::list_active_names(&conn)
}

pub fn create_customer(
    actor: &Actor,
    db: &Db,
    name: &str,
    note: Option<&str>,
) -> AppResult<DebtCustomer> {
    let now = now_ms();
    db.txn(|tx| {
        crate::data::users::verify_actor(tx, actor)?;
        let id = debts::create_customer(tx, None, name, note, actor.user_id, now)?;
        debts::find_customer(tx, id)?.ok_or_else(|| AppError::new("error.customer_missing"))
    })
}

pub fn customers_with_balance(
    actor: &Actor,
    db: &Db,
    query: &str,
) -> AppResult<Vec<(DebtCustomer, i64)>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    debts::list_customers_with_balance(&conn, query)
}

pub fn customer_statement(
    actor: &Actor,
    db: &Db,
    customer_id: i64,
) -> AppResult<(
    DebtCustomer,
    Vec<DebtSummary>,
    Vec<crate::domain::debt::DebtLedgerEntry>,
)> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    debts::customer_statement(&conn, customer_id)
}

pub fn rename_customer(actor: &Actor, db: &Db, customer_id: i64, name: &str) -> AppResult<()> {
    let now = now_ms();
    db.txn(|tx| {
        crate::services::users::require_admin(tx, actor)?;
        debts::rename_customer(tx, customer_id, name)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "debt_customer_renamed",
            "debt_customer",
            Some(&customer_id.to_string()),
            Some(serde_json::json!({"name": name})),
            actor.shift_id,
            now,
        )
    })
}

pub fn merge_customers(actor: &Actor, db: &Db, source_id: i64, target_id: i64) -> AppResult<usize> {
    let now = now_ms();
    db.txn(|tx| {
        crate::services::users::require_admin(tx, actor)?;
        let moved = debts::merge_customers(tx, source_id, target_id)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "debt_customers_merged",
            "debt_customer",
            Some(&source_id.to_string()),
            Some(serde_json::json!({"target_id": target_id, "debts_moved": moved})),
            actor.shift_id,
            now,
        )?;
        Ok(moved)
    })
}

pub fn list(actor: &Actor, db: &Db, filter: &DebtFilter) -> AppResult<Vec<DebtSummary>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    debts::list(&conn, filter)
}

pub fn detail(actor: &Actor, db: &Db, debt_id: i64) -> AppResult<DebtDetail> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    debts::detail(&conn, debt_id)?.ok_or_else(|| AppError::new("error.debt_missing"))
}

fn resolve_customer(tx: &Transaction<'_>, customer_id: i64) -> AppResult<DebtCustomer> {
    let mut customer = debts::find_customer(tx, customer_id)?
        .ok_or_else(|| AppError::new("error.customer_missing"))?;
    let mut seen = std::collections::HashSet::new();
    while let Some(target) = customer.merged_into_id {
        if !seen.insert(customer.id) {
            return Err(AppError::new("error.customer_merge_invalid"));
        }
        customer = debts::find_customer(tx, target)?
            .ok_or_else(|| AppError::new("error.customer_missing"))?;
    }
    Ok(customer)
}

fn customer_for_credit(
    tx: &Transaction<'_>,
    actor: &Actor,
    credit: &CreditSaleRequest,
    now: i64,
) -> AppResult<DebtCustomer> {
    let debtor_choices = credit.customer_id.is_some() as u8
        + credit.system_user_id.is_some() as u8
        + credit
            .new_customer_name
            .as_deref()
            .is_some_and(|name| !name.trim().is_empty()) as u8;
    if debtor_choices > 1 {
        return Err(AppError::new("error.debt_invalid"));
    }
    if let Some(customer_id) = credit.customer_id {
        return resolve_customer(tx, customer_id);
    }
    if let Some(user_id) = credit.system_user_id {
        if let Some(customer) = debts::find_customer_for_user(tx, user_id)? {
            return resolve_customer(tx, customer.id);
        }
        let user =
            users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        if !user.is_active {
            return Err(AppError::new("auth.inactive"));
        }
        let id = debts::create_customer(
            tx,
            Some(user.id),
            &user.display_name,
            None,
            actor.user_id,
            now,
        )?;
        return debts::find_customer(tx, id)?
            .ok_or_else(|| AppError::new("error.customer_missing"));
    }
    let name = credit
        .new_customer_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| AppError::new("error.customer_name"))?;
    let id = debts::create_customer(tx, None, name, credit.note.as_deref(), actor.user_id, now)?;
    debts::find_customer(tx, id)?.ok_or_else(|| AppError::new("error.customer_missing"))
}

pub(crate) fn create_for_sale(
    tx: &Transaction<'_>,
    actor: &Actor,
    sale_id: i64,
    total_minor: i64,
    credit: &CreditSaleRequest,
) -> AppResult<DebtSummary> {
    if credit.client_operation_id.trim().is_empty() || total_minor <= 0 {
        return Err(AppError::new("error.debt_invalid"));
    }
    let now = now_ms();
    let customer = customer_for_credit(tx, actor, credit, now)?;
    let deposit = credit.deposit_amount_minor;
    if deposit < 0 || deposit >= total_minor {
        return Err(AppError::new("error.debt_invalid"));
    }
    let initial_outstanding = total_minor
        .checked_sub(deposit)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    if initial_outstanding <= 0 {
        return Err(AppError::new("error.debt_invalid"));
    }
    let (method, received, change) = if deposit > 0 {
        let method = credit
            .deposit_method
            .filter(|method| matches!(method, PaymentMethod::Cash | PaymentMethod::Card))
            .ok_or_else(|| AppError::new("error.debt_invalid"))?;
        match method {
            PaymentMethod::Cash => {
                let received = credit.cash_received_minor.unwrap_or(0);
                if received < deposit {
                    return Err(AppError::new("error.cash_insufficient"));
                }
                (Some(method), Some(received), Some(received - deposit))
            }
            PaymentMethod::Card => (Some(method), None, None),
            PaymentMethod::Credit => return Err(AppError::new("error.debt_invalid")),
        }
    } else {
        (None, None, None)
    };
    let debt_id = debts::insert_debt(
        tx,
        sale_id,
        customer.id,
        &customer.name,
        total_minor,
        deposit,
        initial_outstanding,
        actor.user_id,
        actor.require_shift()?,
        now,
        credit.due_at,
        credit.note.as_deref(),
        credit.client_operation_id.trim(),
    )?;
    debts::insert_entry(
        tx,
        debt_id,
        DebtEntryType::Charge,
        total_minor,
        total_minor,
        None,
        None,
        None,
        None,
        actor.user_id,
        actor.require_shift()?,
        now,
        None,
    )?;
    if deposit > 0 {
        let shift_id = actor.require_shift()?;
        let payment_entry = debts::insert_entry(
            tx,
            debt_id,
            DebtEntryType::Payment,
            deposit,
            initial_outstanding,
            method,
            received,
            change,
            None,
            actor.user_id,
            shift_id,
            now,
            None,
        )?;
        if let Some(treasury_method) = method.and_then(crate::services::treasury::payment_method) {
            crate::data::treasury::post(
                tx,
                treasury_method,
                deposit,
                crate::domain::treasury::TreasuryEntryType::DebtCollection,
                Some(shift_id),
                Some(actor.user_id),
                None,
                None,
                Some(payment_entry),
                None,
                Some("Credit sale deposit"),
                now,
            )?;
        }
        audit::log(
            tx,
            Some(actor.user_id),
            "debt_payment_received",
            "debt",
            Some(&debt_id.to_string()),
            Some(serde_json::json!({
                "amount_minor": deposit,
                "payment_method": method.map(PaymentMethod::as_str),
                "balance_after_minor": initial_outstanding,
                "initial_payment": true
            })),
            actor.shift_id,
            now,
        )?;
    }
    audit::log(
        tx,
        Some(actor.user_id),
        "debt_created",
        "debt",
        Some(&debt_id.to_string()),
        Some(serde_json::json!({
            "sale_id": sale_id,
            "customer_id": customer.id,
            "customer_name": customer.name,
            "principal_minor": total_minor,
            "initial_payment_minor": deposit,
            "initial_outstanding_minor": initial_outstanding
        })),
        actor.shift_id,
        now,
    )?;
    debts::find(tx, debt_id)?.ok_or_else(|| AppError::new("error.debt_missing"))
}

pub fn pay(
    actor: &Actor,
    db: &Db,
    debt_id: i64,
    amount_minor: i64,
    method: PaymentMethod,
    cash_received_minor: Option<i64>,
    client_operation_id: &str,
) -> AppResult<DebtDetail> {
    if amount_minor <= 0 || client_operation_id.trim().is_empty() {
        return Err(AppError::new("error.debt_invalid"));
    }
    if !matches!(method, PaymentMethod::Cash | PaymentMethod::Card) {
        return Err(AppError::new("error.debt_invalid"));
    }
    let now = now_ms();
    let shift_id = actor.require_shift()?;
    db.txn(|tx| {
        crate::data::users::verify_actor(tx, actor)?;
        let open = crate::data::shifts::current_open(tx)?
            .ok_or_else(|| AppError::new("error.no_active_shift"))?;
        if open.id != shift_id || open.user_id != actor.user_id {
            return Err(AppError::new("error.shift_mismatch"));
        }
        if let Some(existing) =
            debts::find_payment_by_operation(tx, actor.user_id, client_operation_id)?
        {
            return debts::detail(tx, existing.debt_id)?
                .ok_or_else(|| AppError::new("error.debt_missing"));
        }
        let debt = debts::find(tx, debt_id)?.ok_or_else(|| AppError::new("error.debt_missing"))?;
        let outstanding = debts::current_outstanding(tx, debt_id)?;
        if amount_minor > outstanding {
            return Err(AppError::new("error.debt_overpayment"));
        }
        let (received, change) = match method {
            PaymentMethod::Cash => {
                let received = cash_received_minor.unwrap_or(0);
                if received < amount_minor {
                    return Err(AppError::new("error.cash_insufficient"));
                }
                (Some(received), Some(received - amount_minor))
            }
            PaymentMethod::Card => (None, None),
            PaymentMethod::Credit => return Err(AppError::new("error.debt_invalid")),
        };
        let balance = outstanding
            .checked_sub(amount_minor)
            .ok_or_else(|| AppError::new("error.debt_overpayment"))?;
        let payment_entry = debts::insert_entry(
            tx,
            debt_id,
            DebtEntryType::Payment,
            amount_minor,
            balance,
            Some(method),
            received,
            change,
            None,
            actor.user_id,
            shift_id,
            now,
            Some(client_operation_id.trim()),
        )?;
        if let Some(treasury_method) = crate::services::treasury::payment_method(method) {
            crate::data::treasury::post(
                tx,
                treasury_method,
                amount_minor,
                crate::domain::treasury::TreasuryEntryType::DebtCollection,
                Some(shift_id),
                Some(actor.user_id),
                None,
                None,
                Some(payment_entry),
                None,
                Some("Debt payment"),
                now,
            )?;
        }
        debts::set_outstanding(tx, debt_id, debt.principal_minor, balance)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "debt_payment_received",
            "debt",
            Some(&debt_id.to_string()),
            Some(serde_json::json!({
                "amount_minor": amount_minor,
                "payment_method": method.as_str(),
                "balance_after_minor": balance
            })),
            actor.shift_id,
            now,
        )?;
        debts::detail(tx, debt_id)?.ok_or_else(|| AppError::new("error.debt_missing"))
    })
}

pub(crate) fn apply_credit_return(
    tx: &Transaction<'_>,
    actor: &Actor,
    debt_id: i64,
    return_id: i64,
    total_minor: i64,
    monetary_method: Option<PaymentMethod>,
) -> AppResult<(i64, i64)> {
    let now = now_ms();
    let debt = debts::find(tx, debt_id)?.ok_or_else(|| AppError::new("error.debt_missing"))?;
    let outstanding = debts::current_outstanding(tx, debt_id)?;
    let reduction = total_minor.min(outstanding);
    let monetary = total_minor
        .checked_sub(reduction)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    if reduction > 0 {
        let balance = outstanding
            .checked_sub(reduction)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        let entry_id = debts::insert_entry(
            tx,
            debt_id,
            DebtEntryType::ReturnReduction,
            reduction,
            balance,
            None,
            None,
            None,
            Some(return_id),
            actor.user_id,
            actor.require_shift()?,
            now,
            None,
        )?;
        debts::set_outstanding(tx, debt_id, debt.principal_minor, balance)?;
        returns_repo::insert_settlement(
            tx,
            return_id,
            ReturnSettlementKind::DebtReduction,
            reduction,
            Some(entry_id),
        )?;
    }
    if monetary > 0 {
        let method = monetary_method
            .filter(|method| matches!(method, PaymentMethod::Cash | PaymentMethod::Card))
            .ok_or_else(|| AppError::new("error.refund_method_required"))?;
        returns_repo::insert_settlement(
            tx,
            return_id,
            match method {
                PaymentMethod::Cash => ReturnSettlementKind::Cash,
                PaymentMethod::Card => ReturnSettlementKind::Card,
                PaymentMethod::Credit => return Err(AppError::new("error.refund_method_required")),
            },
            monetary,
            None,
        )?;
        if let Some(treasury_method) = crate::services::treasury::payment_method(method) {
            crate::data::treasury::post(
                tx,
                treasury_method,
                -monetary,
                crate::domain::treasury::TreasuryEntryType::Refund,
                Some(actor.require_shift()?),
                Some(actor.user_id),
                None,
                Some(return_id),
                None,
                None,
                Some("Credit return monetary refund"),
                now,
            )?;
        }
    }
    Ok((reduction, monetary))
}
