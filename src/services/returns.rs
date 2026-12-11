use std::collections::HashSet;

use crate::data::db::Db;
use crate::data::returns::ReturnFilter;
use crate::data::sales::SaleFilter;
use crate::data::stock::MovementType;
use crate::data::{audit, receipts, returns as returns_repo, sales, shifts, stock};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::returns::{
    calculate_refund, Return, ReturnDetail, ReturnEligibility, ReturnRequest, ReturnableLine,
};
use crate::domain::sale::{Sale, SaleDetail, SaleStatus};
use crate::domain::user::Actor;
use crate::platform::clock::{business_date, now_ms};

pub fn lookup_by_receipt(actor: &Actor, db: &Db, receipt_no: &str) -> AppResult<SaleDetail> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let sale = sales::find_by_receipt(&conn, receipt_no)?
        .ok_or_else(|| AppError::new("error.sale_not_found"))?;
    let items = sales::items(&conn, sale.id)?;
    let debt = crate::data::debts::find_by_sale(&conn, sale.id)?;
    Ok(SaleDetail { sale, items, debt })
}

pub fn search_sales(actor: &Actor, db: &Db, query: &str) -> AppResult<Vec<Sale>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    // AUD-07: blank query -> recent refundable sales; otherwise match receipt,
    // cashier, or product name/SKU. Fully-refunded sales are excluded.
    let filter = SaleFilter {
        from: None,
        to: None,
        cashier_id: None,
        shift_id: None,
        payment: None,
        status: None,
        query: if query.trim().is_empty() {
            None
        } else {
            Some(query.trim().to_string())
        },
        refundable_only: true,
        limit: 20,
    };
    sales::list(&conn, &filter)
}

pub fn find_sale(actor: &Actor, db: &Db, sale_id: i64) -> AppResult<SaleDetail> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let sale =
        sales::find_by_id(&conn, sale_id)?.ok_or_else(|| AppError::new("error.sale_not_found"))?;
    let items = sales::items(&conn, sale.id)?;
    let debt = crate::data::debts::find_by_sale(&conn, sale.id)?;
    Ok(SaleDetail { sale, items, debt })
}

pub fn eligibility(
    actor: &Actor,
    db: &Db,
    sale_id: i64,
    receiptless: bool,
) -> AppResult<ReturnEligibility> {
    let conn = db.lock()?;
    let current_user = crate::data::users::verify_actor(&conn, actor)?;
    let sale =
        sales::find_by_id(&conn, sale_id)?.ok_or_else(|| AppError::new("error.sale_not_found"))?;
    if !sale.status.can_return() {
        return Err(AppError::new("error.sale_fully_refunded"));
    }
    let items = sales::items(&conn, sale_id)?;
    let now = now_ms();
    let is_late = sale.return_deadline_at.map(|d| now > d).unwrap_or(false);
    let mut lines = Vec::new();
    for item in items {
        if item.remaining_quantity() <= 0 {
            continue;
        }
        lines.push(ReturnableLine {
            sale_item_id: item.id,
            product_id: item.original_product_id,
            name: item.name_snapshot.clone(),
            sold_quantity: item.quantity,
            remaining_quantity: item.remaining_quantity(),
            final_amount_minor: item.final_amount_minor,
            remaining_amount_minor: item.remaining_amount_minor(),
            max_refund_minor: item.remaining_amount_minor(),
            product_available: item.product_id.is_some(),
        });
    }
    if lines.is_empty() {
        return Err(AppError::new("error.sale_fully_refunded"));
    }
    let has_returnable_product = lines.iter().any(|line| line.product_available);
    let can_process = has_returnable_product
        && (current_user.role.is_admin() || (!is_late && sale.return_deadline_at.is_some()));
    let denial_key = if !has_returnable_product {
        Some("error.product_deleted".to_string())
    } else if can_process {
        None
    } else if is_late {
        Some("error.return_late".to_string())
    } else {
        Some("error.return_deadline_missing".to_string())
    };
    Ok(ReturnEligibility {
        sale_id,
        receipt_no: sale.receipt_no,
        deadline_at: sale.return_deadline_at,
        is_late,
        is_receiptless: receiptless,
        can_process,
        denial_key,
        lines,
    })
}

pub fn create_return(actor: &Actor, db: &Db, request: &ReturnRequest) -> AppResult<ReturnDetail> {
    let shift_id = actor.require_shift()?;
    let reason = request.reason.trim();
    if reason.is_empty() {
        return Err(AppError::new("error.reason_required"));
    }
    if request.items.is_empty() {
        return Err(AppError::new("error.return_no_items"));
    }

    let now = now_ms();
    let business = business_date(now);

    db.txn(|tx| {
        let current_user = crate::data::users::verify_actor(tx, actor)?;
        let open =
            shifts::current_open(tx)?.ok_or_else(|| AppError::new("error.no_active_shift"))?;
        if open.id != shift_id || open.user_id != actor.user_id {
            return Err(AppError::new("error.shift_mismatch"));
        }
        crate::data::db::touch_last_seen(tx, now)?;
        shifts::touch(tx, shift_id, now)?;
        let sale = sales::find_by_id(tx, request.sale_id)?
            .ok_or_else(|| AppError::new("error.sale_not_found"))?;
        if !sale.status.can_return() {
            return Err(AppError::new("error.sale_fully_refunded"));
        }
        let items = sales::items(tx, sale.id)?;
        let now_items: std::collections::HashMap<i64, _> =
            items.iter().map(|item| (item.id, item)).collect();
        let is_late = sale.return_deadline_at.map(|d| now > d).unwrap_or(false);
        if !current_user.role.is_admin() {
            if is_late {
                return Err(AppError::new("error.return_late"));
            }
            if sale.return_deadline_at.is_none() {
                return Err(AppError::new("error.return_deadline_missing"));
            }
        }

        let mut seen = HashSet::new();
        let mut selections = Vec::new();
        let mut total_minor = 0i64;
        for selection in &request.items {
            let sale_item_id = selection.sale_item_id;
            let quantity = selection.quantity;
            if quantity <= 0 {
                return Err(AppError::new("error.quantity_positive"));
            }
            if !seen.insert(sale_item_id) {
                return Err(AppError::new("error.return_duplicate_line"));
            }
            let item = now_items
                .get(&sale_item_id)
                .ok_or_else(|| AppError::new("error.return_invalid_line"))?;
            if item.product_id.is_none() {
                return Err(AppError::new("error.product_deleted"));
            }
            if quantity > item.remaining_quantity() {
                return Err(AppError::new("error.return_quantity"));
            }
            let refund = calculate_refund(
                item.remaining_amount_minor(),
                item.remaining_quantity(),
                quantity,
            );
            if refund <= 0 {
                return Err(AppError::new("error.refund_zero"));
            }
            total_minor = total_minor
                .checked_add(refund)
                .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
            selections.push((item, quantity, refund, selection.disposition));
        }

        if total_minor <= 0 {
            return Err(AppError::new("error.refund_zero"));
        }

        let return_no = receipts::next_number(tx, &business, receipts::CounterType::Return, "RET")?;

        let return_id = returns_repo::insert(
            tx,
            &returns_repo::ReturnInsert {
                return_no: &return_no,
                sale_id: sale.id,
                shift_id,
                processed_by: actor.user_id,
                reason,
                total_minor,
                payment_method: sale.payment_method,
                note: request.note.as_deref(),
                created_at: now,
            },
        )?;

        for (item, quantity, refund, disposition) in &selections {
            returns_repo::insert_item(tx, return_id, item.id, *quantity, *refund, *disposition)?;
            sales::apply_refund(tx, item.id, *quantity, *refund)?;
            if *disposition == crate::domain::returns::ReturnDisposition::Sellable {
                stock::write_movement(
                    tx,
                    item.original_product_id,
                    *quantity,
                    MovementType::Return,
                    None,
                    Some(return_id),
                    actor.user_id,
                    Some(&return_no),
                    now,
                )?;
            }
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

        match sale.payment_method {
            crate::domain::sale::PaymentMethod::Cash => {
                returns_repo::insert_settlement(
                    tx,
                    return_id,
                    crate::domain::returns::ReturnSettlementKind::Cash,
                    total_minor,
                    None,
                )?;
                crate::data::treasury::post(
                    tx,
                    crate::domain::treasury::TreasuryMethod::Cash,
                    -total_minor,
                    crate::domain::treasury::TreasuryEntryType::Refund,
                    Some(shift_id),
                    Some(actor.user_id),
                    None,
                    Some(return_id),
                    None,
                    None,
                    Some(&return_no),
                    now,
                )?;
            }
            crate::domain::sale::PaymentMethod::Card => {
                returns_repo::insert_settlement(
                    tx,
                    return_id,
                    crate::domain::returns::ReturnSettlementKind::Card,
                    total_minor,
                    None,
                )?;
                crate::data::treasury::post(
                    tx,
                    crate::domain::treasury::TreasuryMethod::Card,
                    -total_minor,
                    crate::domain::treasury::TreasuryEntryType::Refund,
                    Some(shift_id),
                    Some(actor.user_id),
                    None,
                    Some(return_id),
                    None,
                    None,
                    Some(&return_no),
                    now,
                )?;
            }
            crate::domain::sale::PaymentMethod::Credit => {
                let debt = crate::data::debts::find_by_sale(tx, sale.id)?
                    .ok_or_else(|| AppError::new("error.debt_missing"))?;
                crate::services::debts::apply_credit_return(
                    tx,
                    actor,
                    debt.id,
                    return_id,
                    total_minor,
                    request.monetary_refund_method,
                )?;
            }
        }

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
                "receiptless": request.receiptless,
                "reason": reason
            })),
            Some(shift_id),
            now,
        )?;

        returns_repo::detail(tx, return_id)?.ok_or_else(|| AppError::new("error.return_missing"))
    })
}

pub fn list(actor: &Actor, db: &Db, filter: &ReturnFilter) -> AppResult<Vec<Return>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let mut filter = filter.clone();
    filter.cashier_id =
        crate::services::users::scoped_report_user(&conn, actor, filter.cashier_id)?;
    returns_repo::list(&conn, &filter)
}

pub fn detail(actor: &Actor, db: &Db, return_id: i64) -> AppResult<ReturnDetail> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    returns_repo::detail(&conn, return_id)?.ok_or_else(|| AppError::new("error.return_missing"))
}
