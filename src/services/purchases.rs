use std::collections::HashMap;

use rusqlite::Transaction;

use crate::data::db::Db;
use crate::data::{audit, products, purchases, stock, treasury};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::treasury::{
    PurchaseLineInput, PurchasePayment, PurchaseSourceKind, TreasuryEntryType,
};
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;

#[derive(Debug, Clone)]
pub(crate) struct RecordedPurchaseLine {
    pub stock_movement_id: i64,
    pub product_id: i64,
    pub product_name: String,
    pub product_sku: String,
    pub quantity: i64,
    pub balance_before: i64,
    pub balance_after: i64,
}

#[derive(Debug, Clone)]
pub(crate) struct RecordedPurchase {
    pub purchase_id: i64,
    pub lines: Vec<RecordedPurchaseLine>,
}

fn round_to_egp(value: i128) -> AppResult<i64> {
    let whole = ((value + 50) / 100) * 100;
    i64::try_from(whole).map_err(|_| AppError::new("error.numeric_overflow"))
}

fn weighted_cost(old_stock: i64, old_cost: i64, quantity: i64, unit_cost: i64) -> AppResult<i64> {
    let new_stock = old_stock
        .checked_add(quantity)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    if new_stock <= 0 {
        return Err(AppError::new("error.quantity_positive"));
    }
    let old_value = (old_stock as i128)
        .checked_mul(old_cost as i128)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    let new_value = (quantity as i128)
        .checked_mul(unit_cost as i128)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    let numerator = old_value
        .checked_add(new_value)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    let denominator = new_stock as i128;
    let average = numerator
        .checked_add(denominator / 2)
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?
        / denominator;
    round_to_egp(average)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn record_purchase(
    tx: &Transaction<'_>,
    actor: &Actor,
    shift_id: Option<i64>,
    lines: &[PurchaseLineInput],
    payments: &[PurchasePayment],
    supplier_reference: Option<&str>,
    note: Option<&str>,
    key_id: Option<i64>,
    use_batch: Option<&str>,
    require_active_products: bool,
    now: i64,
) -> AppResult<RecordedPurchase> {
    if lines.is_empty() || payments.is_empty() {
        return Err(AppError::new("error.purchase_invalid"));
    }

    let mut order = Vec::new();
    let mut aggregated: HashMap<i64, (i64, i128)> = HashMap::new();
    for line in lines {
        if line.quantity <= 0 || line.unit_cost_minor < 0 {
            return Err(AppError::new("error.purchase_invalid"));
        }
        let total = (line.quantity as i128)
            .checked_mul(line.unit_cost_minor as i128)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        let entry = aggregated.entry(line.product_id).or_insert_with(|| {
            order.push(line.product_id);
            (0, 0)
        });
        entry.0 = entry
            .0
            .checked_add(line.quantity)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        entry.1 = entry
            .1
            .checked_add(total)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    }

    let mut total_cost = 0i128;
    for product_id in &order {
        let (quantity, cost) = aggregated[product_id];
        let unit_cost = cost
            .checked_add(quantity as i128 / 2)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?
            / quantity as i128;
        total_cost = total_cost
            .checked_add(
                (quantity as i128)
                    .checked_mul(unit_cost)
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))?,
            )
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    }
    let total_cost =
        i64::try_from(total_cost).map_err(|_| AppError::new("error.numeric_overflow"))?;

    let mut paid = 0i64;
    let mut has_pos = false;
    for payment in payments {
        if payment.amount_minor <= 0 {
            return Err(AppError::new("error.purchase_invalid"));
        }
        if payment.source_kind == PurchaseSourceKind::PosComponent {
            has_pos = true;
        }
        paid = paid
            .checked_add(payment.amount_minor)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    }
    if paid != total_cost {
        return Err(AppError::new("error.purchase_payment_mismatch"));
    }
    if has_pos && shift_id.is_none() {
        return Err(AppError::new("error.no_active_shift"));
    }

    let purchase_id = purchases::insert_purchase(
        tx,
        total_cost,
        supplier_reference,
        note,
        actor.user_id,
        shift_id,
        key_id,
        use_batch,
        now,
    )?;

    let mut recorded = Vec::new();
    for product_id in &order {
        let (quantity, cost_total) = aggregated[product_id];
        let product = products::find(tx, *product_id)?
            .ok_or_else(|| AppError::new("error.product_missing"))?;
        if require_active_products && !product.is_active {
            return Err(AppError::new("error.product_inactive"));
        }
        let unit_cost = i64::try_from(
            cost_total
                .checked_add(quantity as i128 / 2)
                .ok_or_else(|| AppError::new("error.numeric_overflow"))?
                / quantity as i128,
        )
        .map_err(|_| AppError::new("error.numeric_overflow"))?;
        let new_balance = stock::write_movement(
            tx,
            product.id,
            quantity,
            stock::MovementType::Adjustment,
            None,
            None,
            actor.user_id,
            Some("Stock purchase"),
            now,
        )?;
        let movement_id: i64 = tx
            .query_row("SELECT last_insert_rowid()", [], |row| row.get(0))
            .map_err(AppError::from)?;
        purchases::insert_line(
            tx,
            purchase_id,
            &product,
            quantity,
            unit_cost,
            i64::try_from(cost_total).map_err(|_| AppError::new("error.numeric_overflow"))?,
            movement_id,
        )?;
        products::set_cost(
            tx,
            product.id,
            weighted_cost(product.stock_qty, product.cost_minor, quantity, unit_cost)?,
            now,
        )?;
        recorded.push(RecordedPurchaseLine {
            stock_movement_id: movement_id,
            product_id: product.id,
            product_name: product.name,
            product_sku: product.sku,
            quantity,
            balance_before: product.stock_qty,
            balance_after: new_balance,
        });
    }

    for payment in payments {
        let entry_id = if payment.source_kind == PurchaseSourceKind::PosComponent {
            Some(treasury::post(
                tx,
                payment.method,
                -payment.amount_minor,
                TreasuryEntryType::StockPurchase,
                shift_id,
                Some(actor.user_id),
                None,
                None,
                None,
                Some(purchase_id),
                supplier_reference,
                now,
            )?)
        } else {
            None
        };
        purchases::insert_payment(
            tx,
            purchase_id,
            payment.source_kind,
            payment.method,
            payment.amount_minor,
            entry_id,
        )?;
    }

    audit::log(
        tx,
        Some(actor.user_id),
        "stock_purchased",
        "stock_purchase",
        Some(&purchase_id.to_string()),
        Some(serde_json::json!({
            "total_cost_minor": total_cost,
            "lines": recorded.len(),
            "payments": payments.len(),
            "supplier_reference": supplier_reference,
            "key_id": key_id
        })),
        shift_id.or(actor.shift_id),
        now,
    )?;

    if purchases::payment_total(tx, purchase_id)? != total_cost {
        return Err(AppError::new("error.purchase_payment_mismatch"));
    }

    Ok(RecordedPurchase {
        purchase_id,
        lines: recorded,
    })
}

pub fn detail(
    actor: &Actor,
    db: &Db,
    purchase_id: i64,
) -> AppResult<crate::domain::treasury::PurchaseReceipt> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    purchases::detail(&conn, purchase_id)
}

#[allow(clippy::too_many_arguments)]
pub fn restock(
    actor: &Actor,
    db: &Db,
    lines: &[PurchaseLineInput],
    payments: &[PurchasePayment],
    supplier_reference: Option<&str>,
    note: Option<&str>,
) -> AppResult<i64> {
    let now = now_ms();
    db.txn(|tx| {
        crate::services::users::require_admin(tx, actor)?;
        let recorded = record_purchase(
            tx,
            actor,
            actor.shift_id,
            lines,
            payments,
            supplier_reference,
            note,
            None,
            None,
            false,
            now,
        )?;
        Ok(recorded.purchase_id)
    })
}
