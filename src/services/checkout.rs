use crate::data::db::Db;
use crate::data::stock::MovementType;
use crate::data::{audit, products, receipts, sales, shifts, stock};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::money::Money;
use crate::domain::product::Product;
use crate::domain::sale::{quote, Cart, CartLine, CheckoutRequest, PaymentMethod, SaleDetail};
use crate::domain::user::Actor;
use crate::platform::clock::{business_date, now_ms, return_deadline};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CartNoticeKind {
    Removed,
    QuantityReduced,
    PriceChanged,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CartNotice {
    pub product_name: String,
    pub kind: CartNoticeKind,
    pub old_value: i64,
    pub new_value: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CartValidation {
    pub cart: Cart,
    pub notices: Vec<CartNotice>,
}

pub fn line_for(product: &Product, quantity: i64) -> CartLine {
    CartLine {
        product_id: product.id,
        name: product.name.clone(),
        sku: product.sku.clone(),
        normal_price_minor: product.price_minor,
        unit_price_minor: product.effective_price_minor(),
        quantity: quantity.max(1),
        cost_minor: product.cost_minor,
        stock_available: product.stock_qty,
        is_active: product.is_active,
    }
}

/// Re-read every cart line before payment. Returns the corrected cart and
/// a list of changes the cashier must acknowledge.
pub fn revalidate(db: &Db, cart: &Cart) -> AppResult<CartValidation> {
    let conn = db.lock()?;
    let mut cart = cart.clone();
    cart.coalesce_duplicates();
    let mut corrected = Cart::default();
    let mut notices = Vec::new();
    for line in &cart.lines {
        let Some(product) = products::find(&conn, line.product_id)? else {
            notices.push(CartNotice {
                product_name: line.name.clone(),
                kind: CartNoticeKind::Removed,
                old_value: line.quantity,
                new_value: 0,
            });
            continue;
        };
        if !product.is_active {
            notices.push(CartNotice {
                product_name: product.name.clone(),
                kind: CartNoticeKind::Removed,
                old_value: line.quantity,
                new_value: 0,
            });
            continue;
        }
        let available = product.stock_qty.max(0);
        let quantity = line.quantity.min(available);
        if quantity <= 0 {
            notices.push(CartNotice {
                product_name: product.name.clone(),
                kind: CartNoticeKind::Removed,
                old_value: line.quantity,
                new_value: 0,
            });
            continue;
        }
        if quantity != line.quantity {
            notices.push(CartNotice {
                product_name: product.name.clone(),
                kind: CartNoticeKind::QuantityReduced,
                old_value: line.quantity,
                new_value: quantity,
            });
        }
        let fresh = line_for(&product, quantity);
        if fresh.unit_price_minor != line.unit_price_minor {
            notices.push(CartNotice {
                product_name: product.name.clone(),
                kind: CartNoticeKind::PriceChanged,
                old_value: line.unit_price_minor,
                new_value: fresh.unit_price_minor,
            });
        }
        corrected.lines.push(fresh);
    }
    Ok(CartValidation {
        cart: corrected,
        notices,
    })
}

pub fn checkout(actor: &Actor, db: &Db, request: &CheckoutRequest) -> AppResult<SaleDetail> {
    let shift_id = actor.require_shift()?;
    if request.cart.lines.is_empty() {
        return Err(AppError::new("error.cart_empty"));
    }
    let now = now_ms();
    let business = business_date(now);
    let mut cart = request.cart.clone();
    cart.coalesce_duplicates();

    db.txn(|tx| {
        crate::data::users::verify_actor(tx, actor)?;
        if request.payment_method == PaymentMethod::Credit {
            let credit = request
                .credit
                .as_ref()
                .ok_or_else(|| AppError::new("error.debt_invalid"))?;
            if let Some(existing) = crate::data::debts::find_by_operation(
                tx,
                actor.user_id,
                &credit.client_operation_id,
            )? {
                return sales::detail(tx, existing.sale_id)?
                    .ok_or_else(|| AppError::new("error.sale_missing"));
            }
        }
        // AUD-12: read authoritative settings inside the transaction rather
        // than trusting `&Settings` captured from UI state outside it.
        let settings = crate::data::settings::load(tx)?;
        let prefix = if settings.receipt_prefix.trim().is_empty() {
            "INV".to_string()
        } else {
            settings.receipt_prefix.trim().to_string()
        };
        let open =
            shifts::current_open(tx)?.ok_or_else(|| AppError::new("error.no_active_shift"))?;
        if open.id != shift_id || open.user_id != actor.user_id {
            return Err(AppError::new("error.shift_mismatch"));
        }
        crate::data::db::touch_last_seen(tx, now)?;
        shifts::touch(tx, shift_id, now)?;

        let mut authoritative = Cart::default();
        let mut checked = Vec::new();
        for line in &cart.lines {
            if line.quantity <= 0 {
                return Err(AppError::new("error.quantity_positive"));
            }
            let product = products::find(tx, line.product_id)?
                .ok_or_else(|| AppError::new("error.product_missing"))?;
            if !product.is_active {
                return Err(AppError::with_detail(
                    "error.product_inactive",
                    product.name.clone(),
                ));
            }
            if product.stock_qty < line.quantity {
                return Err(AppError::with_detail(
                    "error.insufficient_stock",
                    format!(
                        "{} ({} <= {})",
                        product.name, product.stock_qty, line.quantity
                    ),
                ));
            }
            if product.effective_price_minor() != line.unit_price_minor {
                return Err(AppError::new("error.cart_changed"));
            }
            checked.push((product.clone(), line.quantity));
            authoritative.lines.push(line_for(&product, line.quantity));
        }

        let priced = quote(&authoritative, settings.tax_config());
        if priced.has_overflow {
            return Err(AppError::new("error.numeric_overflow"));
        }
        if priced.total_minor <= 0 {
            return Err(AppError::new("error.total_positive"));
        }
        if request.offer_discount_minor < 0 {
            return Err(AppError::new("error.invalid_amount"));
        }
        let offer_allocations =
            crate::domain::sale::allocate_offer(&priced.lines, request.offer_discount_minor)?;
        let payable_total = priced
            .total_minor
            .checked_sub(request.offer_discount_minor)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        if payable_total <= 0 {
            return Err(AppError::new("error.total_positive"));
        }
        let offer_note = request
            .offer_note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty());

        let (cash_received, change) = match request.payment_method {
            PaymentMethod::Cash => {
                let received = request.cash_received_minor.unwrap_or(0);
                if received < payable_total {
                    return Err(AppError::new("error.cash_insufficient"));
                }
                (Some(received), Some(received - payable_total))
            }
            PaymentMethod::Card => (None, None),
            PaymentMethod::Credit => {
                if request.credit.is_none() {
                    return Err(AppError::new("error.debt_invalid"));
                }
                (None, None)
            }
        };

        let receipt_no =
            receipts::next_number(tx, &business, receipts::CounterType::Sale, prefix.as_str())?;

        let sale_id = sales::insert(
            tx,
            &sales::SaleInsert {
                receipt_no: &receipt_no,
                shift_id,
                cashier_id: actor.user_id,
                subtotal_minor: priced.subtotal_minor,
                discount_total_minor: priced.discount_total_minor,
                tax_total_minor: priced.tax_total_minor,
                total_minor: payable_total,
                payment_method: request.payment_method,
                cash_received_minor: cash_received,
                change_minor: change,
                return_window_days: settings.return_window_days,
                return_deadline_at: Some(return_deadline(now, settings.return_window_days)),
                tax_rate_bps: if settings.tax_enabled {
                    settings.tax_rate_bps
                } else {
                    0
                },
                tax_inclusive: settings.tax_inclusive,
                created_at: now,
                offer_discount_minor: request.offer_discount_minor,
                offer_note,
                offered_by_user_id: (request.offer_discount_minor > 0).then_some(actor.user_id),
            },
        )?;

        if request.payment_method != PaymentMethod::Credit {
            crate::data::treasury::post(
                tx,
                payable_total,
                crate::domain::treasury::TreasuryEntryType::Sale,
                Some(shift_id),
                Some(actor.user_id),
                Some(sale_id),
                None,
                None,
                None,
                Some(&receipt_no),
                now,
            )?;
        }

        for (index, (line, (product, quantity))) in
            priced.lines.iter().zip(checked.iter()).enumerate()
        {
            sales::insert_item(tx, sale_id, line, offer_allocations[index])?;
            stock::write_movement(
                tx,
                product.id,
                -quantity,
                MovementType::Sale,
                Some(sale_id),
                None,
                actor.user_id,
                Some(&receipt_no),
                now,
            )?;
        }

        if request.payment_method == PaymentMethod::Credit {
            let credit = request
                .credit
                .as_ref()
                .ok_or_else(|| AppError::new("error.debt_invalid"))?;
            crate::services::debts::create_for_sale(tx, actor, sale_id, payable_total, credit)?;
        }

        audit::log(
            tx,
            Some(actor.user_id),
            "sale_completed",
            "sale",
            Some(&sale_id.to_string()),
            Some(serde_json::json!({
                "receipt_no": receipt_no,
                "total_minor": payable_total,
                "products_total_minor": priced.total_minor,
                "offer_discount_minor": request.offer_discount_minor,
                "offer_note": offer_note,
                "payment_method": request.payment_method.as_str(),
                "items": priced.lines.len()
            })),
            Some(shift_id),
            now,
        )?;

        sales::detail(tx, sale_id)?.ok_or_else(|| AppError::new("error.sale_missing"))
    })
}

/// Cash amount due/change helpers used by the payment modal.
pub fn change_for(total_minor: i64, received_minor: i64) -> Money {
    Money(received_minor.saturating_sub(total_minor).max(0))
}
