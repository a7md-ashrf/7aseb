use std::collections::HashSet;

use crate::data::db::Db;
use crate::data::returns::ReturnFilter;
use crate::data::sales::{self as sales_repo, SaleFilter};
use crate::data::stock::MovementType;
use crate::data::{audit, receipts, returns as returns_repo, sales, shifts, stock};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::returns::{
    calculate_refund, Return, ReturnDetail, ReturnEligibility, ReturnRequest, ReturnableLine,
};
use crate::domain::sale::{Sale, SaleDetail, SaleStatus};
use crate::domain::settings::Settings;
use crate::domain::user::Actor;
use crate::platform::clock::{business_date, now_ms};
use crate::services::approvals;
use crate::services::password::PasswordHasher;

pub fn lookup_by_receipt(db: &Db, receipt_no: &str) -> AppResult<SaleDetail> {
    let conn = db.lock()?;
    let sale = sales::find_by_receipt(&conn, receipt_no)?
        .ok_or_else(|| AppError::new("error.sale_not_found"))?;
    let items = sales::items(&conn, sale.id)?;
    Ok(SaleDetail { sale, items })
}

pub fn admin_search_sales(actor: &Actor, db: &Db, query: &str) -> AppResult<Vec<Sale>> {
    actor.require_admin()?;
    let conn = db.lock()?;
    let filter = SaleFilter {
        from: None,
        to: None,
        cashier_id: None,
        shift_id: None,
        payment: None,
        status: None,
        query: Some(query.to_string()),
        limit: 20,
    };
    sales::list(&conn, &filter)
}

pub fn admin_find_sale(actor: &Actor, db: &Db, sale_id: i64) -> AppResult<SaleDetail> {
    actor.require_admin()?;
    let conn = db.lock()?;
    let sale =
        sales::find_by_id(&conn, sale_id)?.ok_or_else(|| AppError::new("error.sale_not_found"))?;
    let items = sales::items(&conn, sale.id)?;
    Ok(SaleDetail { sale, items })
}

pub fn eligibility(
    actor: &Actor,
    db: &Db,
    sale_id: i64,
    settings: &Settings,
    receiptless: bool,
) -> AppResult<ReturnEligibility> {
    let conn = db.lock()?;
    if !actor.role.is_admin() {
        if !settings.allow_cashier_returns {
            return Err(AppError::new("error.cashier_returns_disabled"));
        }
        if receiptless {
            return Err(AppError::new("error.receipt_required"));
        }
    }
    let sale =
        sales::find_by_id(&conn, sale_id)?.ok_or_else(|| AppError::new("error.sale_not_found"))?;
    if !sale.status.can_return() {
        return Err(AppError::new("error.sale_fully_refunded"));
    }
    let items = sales::items(&conn, sale_id)?;
    let now = now_ms();
    let is_late = sale.return_deadline_at.map(|d| now > d).unwrap_or(false);
    let requires_approval = !actor.role.is_admin() && is_late;
    let mut lines = Vec::new();
    for item in items {
        if item.remaining_quantity() <= 0 {
            continue;
        }
        lines.push(ReturnableLine {
            sale_item_id: item.id,
            product_id: item.product_id,
            name: item.name_snapshot.clone(),
            unit: item.unit_snapshot.clone(),
            sold_quantity: item.quantity,
            remaining_quantity: item.remaining_quantity(),
            final_amount_minor: item.final_amount_minor,
            remaining_amount_minor: item.remaining_amount_minor(),
            max_refund_minor: item.remaining_amount_minor(),
        });
    }
    if lines.is_empty() {
        return Err(AppError::new("error.sale_fully_refunded"));
    }
    let approval_reason = if is_late {
        Some("late".to_string())
    } else {
        None
    };
    Ok(ReturnEligibility {
        sale_id,
        receipt_no: sale.receipt_no,
        deadline_at: sale.return_deadline_at,
        is_late,
        is_receiptless: receiptless,
        requires_approval,
        approval_reason,
        lines,
    })
}

pub fn create_return(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    settings: &Settings,
    request: &ReturnRequest,
) -> AppResult<ReturnDetail> {
    let shift_id = actor.require_shift()?;
    let reason = request.reason.trim();
    if reason.is_empty() {
        return Err(AppError::new("error.reason_required"));
    }
    if request.items.is_empty() {
        return Err(AppError::new("error.return_no_items"));
    }
    if request.receiptless && !actor.role.is_admin() {
        return Err(AppError::new("error.receipt_required"));
    }
    if !actor.role.is_admin() && !settings.allow_cashier_returns {
        return Err(AppError::new("error.cashier_returns_disabled"));
    }

    let now = now_ms();
    let business = business_date(now);

    db.txn(|tx| {
        let sale = sales::find_by_id(tx, request.sale_id)?
            .ok_or_else(|| AppError::new("error.sale_not_found"))?;
        if !actor.role.is_admin() && settings.require_receipt_for_cashier_return {
            let provided = request.receipt_no.as_deref().map(str::trim);
            if provided != Some(sale.receipt_no.as_str()) {
                return Err(AppError::new("error.receipt_required"));
            }
        }
        if !sale.status.can_return() {
            return Err(AppError::new("error.sale_fully_refunded"));
        }
        let items = sales::items(tx, sale.id)?;
        let now_items: std::collections::HashMap<i64, _> =
            items.iter().map(|item| (item.id, item)).collect();
        let is_late = sale.return_deadline_at.map(|d| now > d).unwrap_or(false);

        let mut seen = HashSet::new();
        let mut selections = Vec::new();
        let mut total_minor = 0i64;
        for (sale_item_id, quantity) in &request.items {
            if *quantity <= 0 {
                return Err(AppError::new("error.quantity_positive"));
            }
            if !seen.insert(*sale_item_id) {
                return Err(AppError::new("error.return_duplicate_line"));
            }
            let item = now_items
                .get(sale_item_id)
                .ok_or_else(|| AppError::new("error.return_invalid_line"))?;
            if *quantity > item.remaining_quantity() {
                return Err(AppError::new("error.return_quantity"));
            }
            let refund = calculate_refund(
                item.remaining_amount_minor(),
                item.remaining_quantity(),
                *quantity,
            );
            if refund <= 0 {
                return Err(AppError::new("error.refund_zero"));
            }
            total_minor += refund;
            selections.push((item, *quantity, refund));
        }

        if total_minor <= 0 {
            return Err(AppError::new("error.refund_zero"));
        }

        let over_threshold = settings.refund_admin_threshold_minor > 0
            && total_minor > settings.refund_admin_threshold_minor;

        let mut approval_reasons = Vec::new();
        if is_late {
            approval_reasons.push("late");
        }
        if over_threshold {
            approval_reasons.push("threshold");
        }
        if request.receiptless {
            approval_reasons.push("receiptless");
        }
        let needs_approval = is_late || over_threshold || request.receiptless;

        let approved_by: Option<i64> = if needs_approval {
            if actor.role.is_admin() {
                Some(actor.user_id)
            } else {
                if !settings.manager_override_enabled {
                    return Err(AppError::new("error.approval_disabled"));
                }
                let Some(credentials) = &request.approval else {
                    return Err(AppError::new("return.approval_required"));
                };
                let approval = approvals::verify_manager(
                    tx,
                    hasher,
                    &credentials.username,
                    &credentials.password,
                    "return",
                    now,
                )?;
                Some(approval.id)
            }
        } else {
            None
        };

        let approval_reason = if approval_reasons.is_empty() {
            None
        } else {
            Some(approval_reasons.join(","))
        };

        let return_no = receipts::next_number(tx, &business, receipts::CounterType::Return, "RET")?;

        let return_id = returns_repo::insert(
            tx,
            &returns_repo::ReturnInsert {
                return_no: &return_no,
                sale_id: sale.id,
                shift_id,
                processed_by: actor.user_id,
                approved_by,
                approval_reason: approval_reason.as_deref(),
                reason,
                total_minor,
                payment_method: sale.payment_method,
                note: request.note.as_deref(),
                created_at: now,
            },
        )?;

        for (item, quantity, refund) in &selections {
            returns_repo::insert_item(tx, return_id, item.id, *quantity, *refund)?;
            sales::apply_refund(tx, item.id, *quantity, *refund)?;
            stock::write_movement(
                tx,
                item.product_id,
                *quantity,
                MovementType::Return,
                None,
                Some(return_id),
                actor.user_id,
                Some(&return_no),
                now,
            )?;
        }

        let refreshed = sales::items(tx, sale.id)?;
        let all_refunded = refreshed
            .iter()
            .all(|item| item.refunded_quantity >= item.quantity);
        let any_refunded = refreshed.iter().any(|item| item.refunded_quantity > 0);
        let status = if all_refunded {
            SaleStatus::FullyRefunded
        } else if any_refunded {
            SaleStatus::PartiallyRefunded
        } else {
            SaleStatus::Completed
        };
        sales::update_status(tx, sale.id, status)?;

        audit::log(
            tx,
            Some(actor.user_id),
            "return_created",
            "return",
            Some(&return_id.to_string()),
            Some(serde_json::json!({
                "return_no": return_no,
                "sale_id": sale.id,
                "receipt_no": sale.receipt_no,
                "total_minor": total_minor,
                "items": selections.len(),
                "late": is_late,
                "over_threshold": over_threshold,
                "receiptless": request.receiptless,
                "approved_by": approved_by,
                "reason": reason
            })),
            Some(shift_id),
            now,
        )?;

        returns_repo::detail(tx, return_id)?.ok_or_else(|| AppError::new("error.return_missing"))
    })
}

pub fn list(actor: &Actor, db: &Db, filter: &ReturnFilter) -> AppResult<Vec<Return>> {
    let conn = db.lock()?;
    let mut filter = filter.clone();
    if !actor.role.is_admin() {
        filter.cashier_id = Some(actor.user_id);
    }
    returns_repo::list(&conn, &filter)
}

pub fn detail(actor: &Actor, db: &Db, return_id: i64) -> AppResult<ReturnDetail> {
    let conn = db.lock()?;
    let ret = returns_repo::find_by_id(&conn, return_id)?
        .ok_or_else(|| AppError::new("error.return_missing"))?;
    if !actor.role.is_admin() && ret.processed_by != actor.user_id {
        return Err(AppError::new("error.forbidden"));
    }
    returns_repo::detail(&conn, return_id)?.ok_or_else(|| AppError::new("error.return_missing"))
}

pub fn find_by_no(actor: &Actor, db: &Db, return_no: &str) -> AppResult<ReturnDetail> {
    let conn = db.lock()?;
    let ret = returns_repo::find_by_no(&conn, return_no)?
        .ok_or_else(|| AppError::new("error.return_missing"))?;
    if !actor.role.is_admin() && ret.processed_by != actor.user_id {
        return Err(AppError::new("error.forbidden"));
    }
    returns_repo::detail(&conn, ret.id)?.ok_or_else(|| AppError::new("error.return_missing"))
}

/// Close any open shift for a user after a password reset, used by admin flows.
pub fn end_shift_after_reset(db: &Db, user_id: i64, actor_id: i64) -> AppResult<()> {
    let conn = db.lock()?;
    let now = now_ms();
    if let Some(open) = shifts::current_open(&conn)? {
        if open.user_id == user_id {
            let _ = crate::services::auth::close_user_shift(
                &conn,
                user_id,
                actor_id,
                crate::domain::shift::END_REASON_PASSWORD_RESET,
                "أُنهيت الوردية بعد إعادة تعيين كلمة المرور",
                now,
            )?;
        }
    }
    Ok(())
}

/// Compatibility wrapper used by report views.
pub fn sales_for_return(
    conn: &rusqlite::Connection,
    receipt: &str,
) -> AppResult<Option<SaleDetail>> {
    let Some(sale) = sales_repo::find_by_receipt(conn, receipt)? else {
        return Ok(None);
    };
    let items = sales_repo::items(conn, sale.id)?;
    Ok(Some(SaleDetail { sale, items }))
}
