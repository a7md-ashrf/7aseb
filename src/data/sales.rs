use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::sale::{PaymentMethod, PricedLine, Sale, SaleDetail, SaleItem, SaleStatus};

const SALE_COLUMNS: &str = "s.id, s.receipt_no, s.shift_id, s.cashier_id, u.display_name,
    s.subtotal_minor, s.discount_total_minor, s.tax_total_minor, s.total_minor,
    s.payment_method, s.cash_received_minor, s.change_minor, s.status,
    s.return_window_days, s.return_deadline_at, s.tax_rate_bps, s.tax_inclusive, s.created_at,
    s.offer_discount_minor, s.offer_note, s.offered_by_user_id";

fn map_sale(row: &rusqlite::Row<'_>) -> rusqlite::Result<Sale> {
    Ok(Sale {
        id: row.get(0)?,
        receipt_no: row.get(1)?,
        shift_id: row.get(2)?,
        cashier_id: row.get(3)?,
        cashier_name: row.get(4)?,
        subtotal_minor: row.get(5)?,
        discount_total_minor: row.get(6)?,
        tax_total_minor: row.get(7)?,
        total_minor: row.get(8)?,
        payment_method: PaymentMethod::parse(&row.get::<_, String>(9)?).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                9,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid sale payment method",
                )),
            )
        })?,
        cash_received_minor: row.get(10)?,
        change_minor: row.get(11)?,
        status: SaleStatus::parse(&row.get::<_, String>(12)?),
        return_window_days: row.get(13)?,
        return_deadline_at: row.get(14)?,
        tax_rate_bps: row.get(15)?,
        tax_inclusive: row.get::<_, i64>(16)? == 1,
        created_at: row.get(17)?,
        offer_discount_minor: row.get(18)?,
        offer_note: row.get(19)?,
        offered_by_user_id: row.get(20)?,
    })
}

const ITEM_COLUMNS: &str =
    "id, sale_id, original_product_id, product_id, name_snapshot, sku_snapshot,
    unit_snapshot, unit_price_minor, discount_minor, quantity, tax_minor, final_amount_minor,
    cost_snapshot_minor, refunded_quantity, refunded_amount_minor, offer_allocated_minor";

fn map_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<SaleItem> {
    Ok(SaleItem {
        id: row.get(0)?,
        sale_id: row.get(1)?,
        original_product_id: row.get(2)?,
        product_id: row.get(3)?,
        name_snapshot: row.get(4)?,
        sku_snapshot: row.get(5)?,
        unit_snapshot: row.get(6)?,
        unit_price_minor: row.get(7)?,
        discount_minor: row.get(8)?,
        quantity: row.get(9)?,
        tax_minor: row.get(10)?,
        final_amount_minor: row.get(11)?,
        cost_snapshot_minor: row.get(12)?,
        refunded_quantity: row.get(13)?,
        refunded_amount_minor: row.get(14)?,
        offer_allocated_minor: row.get(15)?,
    })
}

pub struct SaleInsert<'a> {
    pub receipt_no: &'a str,
    pub shift_id: i64,
    pub cashier_id: i64,
    pub subtotal_minor: i64,
    pub discount_total_minor: i64,
    pub tax_total_minor: i64,
    pub total_minor: i64,
    pub payment_method: PaymentMethod,
    pub cash_received_minor: Option<i64>,
    pub change_minor: Option<i64>,
    pub return_window_days: i64,
    pub return_deadline_at: Option<i64>,
    pub tax_rate_bps: i64,
    pub tax_inclusive: bool,
    pub created_at: i64,
    pub offer_discount_minor: i64,
    pub offer_note: Option<&'a str>,
    pub offered_by_user_id: Option<i64>,
}

pub fn insert(conn: &Connection, sale: &SaleInsert<'_>) -> AppResult<i64> {
    conn.execute(
        "INSERT INTO sales(
            receipt_no, shift_id, cashier_id, subtotal_minor, discount_total_minor,
            tax_total_minor, total_minor, payment_method, cash_received_minor, change_minor,
            status, return_window_days, return_deadline_at, tax_rate_bps, tax_inclusive, created_at,
            offer_discount_minor, offer_note, offered_by_user_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'completed', ?11, ?12, ?13, ?14, ?15,
                   ?16, ?17, ?18)",
        params![
            sale.receipt_no,
            sale.shift_id,
            sale.cashier_id,
            sale.subtotal_minor,
            sale.discount_total_minor,
            sale.tax_total_minor,
            sale.total_minor,
            sale.payment_method.as_str(),
            sale.cash_received_minor,
            sale.change_minor,
            sale.return_window_days,
            sale.return_deadline_at,
            sale.tax_rate_bps,
            if sale.tax_inclusive { 1 } else { 0 },
            sale.created_at,
            sale.offer_discount_minor,
            sale.offer_note,
            sale.offered_by_user_id,
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn insert_item(
    conn: &Connection,
    sale_id: i64,
    line: &PricedLine,
    offer_allocated_minor: i64,
) -> AppResult<i64> {
    conn.execute(
        "INSERT INTO sale_items(
            sale_id, original_product_id, product_id, name_snapshot, sku_snapshot, unit_snapshot,
            unit_price_minor, discount_minor, quantity, tax_minor, final_amount_minor,
            cost_snapshot_minor, refunded_quantity, refunded_amount_minor, offer_allocated_minor
         ) VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, 0, ?12)",
        params![
            sale_id,
            line.product_id,
            line.name,
            line.sku,
            "", // `unit_snapshot` is retained for old receipts; new sales have no unit.
            line.unit_price_minor,
            line.discount_minor,
            line.quantity,
            line.tax_minor,
            line.final_amount_minor,
            line.cost_minor,
            offer_allocated_minor,
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn find_by_id(conn: &Connection, id: i64) -> AppResult<Option<Sale>> {
    let sql = format!(
        "SELECT {SALE_COLUMNS} FROM sales s JOIN users u ON u.id = s.cashier_id WHERE s.id = ?1"
    );
    conn.query_row(&sql, [id], map_sale)
        .optional()
        .map_err(AppError::from)
}

pub fn find_by_receipt(conn: &Connection, receipt_no: &str) -> AppResult<Option<Sale>> {
    let sql = format!(
        "SELECT {SALE_COLUMNS} FROM sales s JOIN users u ON u.id = s.cashier_id
         WHERE s.receipt_no = ?1"
    );
    conn.query_row(&sql, [receipt_no.trim()], map_sale)
        .optional()
        .map_err(AppError::from)
}

pub fn items(conn: &Connection, sale_id: i64) -> AppResult<Vec<SaleItem>> {
    let sql = format!("SELECT {ITEM_COLUMNS} FROM sale_items WHERE sale_id = ?1 ORDER BY id");
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map([sale_id], map_item)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn detail(conn: &Connection, sale_id: i64) -> AppResult<Option<SaleDetail>> {
    let Some(sale) = find_by_id(conn, sale_id)? else {
        return Ok(None);
    };
    let items = items(conn, sale_id)?;
    let debt = crate::data::debts::find_by_sale(conn, sale_id)?;
    Ok(Some(SaleDetail { sale, items, debt }))
}

pub struct SaleFilter {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub cashier_id: Option<i64>,
    pub shift_id: Option<i64>,
    pub payment: Option<PaymentMethod>,
    pub status: Option<SaleStatus>,
    pub query: Option<String>,
    /// AUD-07: restrict to sales that are not fully refunded (refundable).
    pub refundable_only: bool,
    pub limit: i64,
}

pub fn list(conn: &Connection, filter: &SaleFilter) -> AppResult<Vec<Sale>> {
    let mut sql =
        format!("SELECT {SALE_COLUMNS} FROM sales s JOIN users u ON u.id = s.cashier_id WHERE 1=1");
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(from) = filter.from {
        args.push(from.into());
        sql.push_str(&format!(" AND s.created_at >= ?{}", args.len()));
    }
    if let Some(to) = filter.to {
        args.push(to.into());
        sql.push_str(&format!(" AND s.created_at < ?{}", args.len()));
    }
    if let Some(cashier_id) = filter.cashier_id {
        args.push(cashier_id.into());
        sql.push_str(&format!(" AND s.cashier_id = ?{}", args.len()));
    }
    if let Some(shift_id) = filter.shift_id {
        args.push(shift_id.into());
        sql.push_str(&format!(" AND s.shift_id = ?{}", args.len()));
    }
    if let Some(payment) = filter.payment {
        args.push(payment.as_str().to_string().into());
        sql.push_str(&format!(" AND s.payment_method = ?{}", args.len()));
    }
    if let Some(status) = filter.status {
        args.push(status.as_str().to_string().into());
        sql.push_str(&format!(" AND s.status = ?{}", args.len()));
    }
    if let Some(query) = filter.query.as_ref().filter(|q| !q.trim().is_empty()) {
        // AUD-07: match receipt number, cashier name, or product name/SKU.
        let like = crate::domain::text::like_contains(query.trim());
        args.push(like.clone().into());
        args.push(like.clone().into());
        args.push(like.clone().into());
        args.push(like.into());
        let n = args.len();
        sql.push_str(&format!(
            " AND (s.receipt_no LIKE ?{} ESCAPE '\\'
                   OR u.display_name LIKE ?{} ESCAPE '\\'
                   OR EXISTS (SELECT 1 FROM sale_items si WHERE si.sale_id = s.id
                              AND (si.name_snapshot LIKE ?{} ESCAPE '\\'
                                   OR si.sku_snapshot LIKE ?{} ESCAPE '\\')))",
            n - 3,
            n - 2,
            n - 1,
            n
        ));
    }
    if filter.refundable_only {
        sql.push_str(" AND s.status <> 'fully_refunded'");
    }
    sql.push_str(" ORDER BY s.created_at DESC, s.id DESC");
    if filter.limit > 0 {
        args.push(filter.limit.clamp(1, 2000).into());
        sql.push_str(&format!(" LIMIT ?{}", args.len()));
    }
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), map_sale)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn update_status(conn: &Connection, sale_id: i64, status: SaleStatus) -> AppResult<()> {
    conn.execute(
        "UPDATE sales SET status = ?1 WHERE id = ?2",
        params![status.as_str(), sale_id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn apply_refund(
    conn: &Connection,
    sale_item_id: i64,
    quantity: i64,
    amount_minor: i64,
) -> AppResult<()> {
    let changed = conn
        .execute(
            "UPDATE sale_items SET refunded_quantity = refunded_quantity + ?1,
             refunded_amount_minor = refunded_amount_minor + ?2
             WHERE id = ?3 AND refunded_quantity + ?1 <= quantity
               AND refunded_amount_minor + ?2 <= final_amount_minor - offer_allocated_minor",
            params![quantity, amount_minor, sale_item_id],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.return_quantity"));
    }
    Ok(())
}

pub fn range_totals(
    conn: &Connection,
    from: i64,
    to: i64,
    cashier_id: Option<i64>,
) -> AppResult<(i64, i64, i64, i64)> {
    // `SUM` overflows i64 -> SQLite "integer overflow" -> error.numeric_overflow.
    let (cashier_clause, params): (&str, Vec<rusqlite::types::Value>) = match cashier_id {
        Some(id) => (
            " AND s.cashier_id = ?3",
            vec![from.into(), to.into(), id.into()],
        ),
        None => ("", vec![from.into(), to.into()]),
    };
    conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(CAST(SUM(total_minor) AS INTEGER), 0),
                    COALESCE(CAST(SUM(tax_total_minor) AS INTEGER), 0),
                    COALESCE(CAST(SUM(discount_total_minor) AS INTEGER), 0)
             FROM sales s WHERE s.created_at >= ?1 AND s.created_at < ?2{cashier_clause}"
        ),
        rusqlite::params_from_iter(params.iter()),
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )
    .map_err(AppError::from)
}

/// Net sales and net tax for a date range: sale lines minus everything already
/// refunded. `range_totals` deliberately reports gross sales + refunds
/// separately; this provides the reconciled net figures.
/// `cashier_id`, when set, restricts to sales made by that user.
///
/// Aggregated in Rust with `i128` checked math (AUD-05): SQLite would silently
/// promote `tax_minor * kept` overflow to REAL and clamp `CAST(... AS INTEGER)`
/// to `i64::MAX`. Overflow -> `error.numeric_overflow`.
pub fn net_totals(
    conn: &Connection,
    from: i64,
    to: i64,
    cashier_id: Option<i64>,
) -> AppResult<(i64, i64)> {
    let (cashier_clause, params): (&str, Vec<rusqlite::types::Value>) = match cashier_id {
        Some(id) => (
            " AND s.cashier_id = ?3",
            vec![from.into(), to.into(), id.into()],
        ),
        None => ("", vec![from.into(), to.into()]),
    };
    let sql = format!(
        "SELECT si.final_amount_minor, si.refunded_amount_minor, si.offer_allocated_minor,
                si.tax_minor, si.quantity, si.refunded_quantity
         FROM sale_items si JOIN sales s ON s.id = si.sale_id
         WHERE s.created_at >= ?1 AND s.created_at < ?2{cashier_clause}"
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params.iter()), |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })
        .map_err(AppError::from)?;

    let mut net: i128 = 0;
    let mut net_tax: i128 = 0;
    for row in rows {
        let (final_amount, refunded_amount, offer, tax, quantity, refunded_quantity) =
            row.map_err(AppError::from)?;
        net = net
            .checked_add(final_amount as i128 - refunded_amount as i128 - offer as i128)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        if refunded_quantity < quantity && quantity > 0 {
            let kept = quantity as i128 - refunded_quantity as i128;
            // Original SQL rounding: (tax * kept + quantity / 2) / quantity.
            let kept_tax = (tax as i128)
                .checked_mul(kept)
                .and_then(|value| value.checked_add(quantity as i128 / 2))
                .ok_or_else(|| AppError::new("error.numeric_overflow"))?
                / quantity as i128;
            net_tax = net_tax
                .checked_add(kept_tax)
                .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        }
    }
    Ok((i128_to_i64(net)?, i128_to_i64(net_tax)?))
}

/// Profit for a date range, aggregated in Rust with `i128` checked math
/// (AUD-05). `cashier_id`, when set, restricts to sales made by that user.
pub fn profit_range(
    conn: &Connection,
    from: i64,
    to: i64,
    cashier_id: Option<i64>,
) -> AppResult<i64> {
    let (cashier_clause, params): (&str, Vec<rusqlite::types::Value>) = match cashier_id {
        Some(id) => (
            " AND s.cashier_id = ?3",
            vec![from.into(), to.into(), id.into()],
        ),
        None => ("", vec![from.into(), to.into()]),
    };
    let sql = format!(
        "SELECT si.final_amount_minor, si.refunded_amount_minor, si.offer_allocated_minor,
                si.tax_minor, si.quantity, si.refunded_quantity, si.cost_snapshot_minor,
                (SELECT COALESCE(SUM(ri.quantity), 0) FROM return_items ri
                 WHERE ri.sale_item_id = si.id AND ri.disposition <> 'sellable')
         FROM sale_items si JOIN sales s ON s.id = si.sale_id
         WHERE s.created_at >= ?1 AND s.created_at < ?2{cashier_clause}"
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params.iter()), |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
            ))
        })
        .map_err(AppError::from)?;

    let mut profit: i128 = 0;
    for row in rows {
        let (
            final_amount,
            refunded_amount,
            offer,
            tax,
            quantity,
            refunded_quantity,
            cost,
            non_sellable,
        ) = row.map_err(AppError::from)?;
        let mut contribution: i128 = 0;
        if refunded_quantity < quantity {
            let kept = quantity as i128 - refunded_quantity as i128;
            let kept_tax = if quantity > 0 {
                (tax as i128)
                    .checked_mul(kept)
                    .and_then(|value| value.checked_add(quantity as i128 / 2))
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))?
                    / quantity as i128
            } else {
                0
            };
            contribution = (final_amount as i128 - refunded_amount as i128 - offer as i128)
                .checked_sub(kept_tax)
                .and_then(|value| {
                    kept.checked_mul(cost as i128)
                        .and_then(|cost_total| value.checked_sub(cost_total))
                })
                .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        }
        // Damaged/write-off units left the sellable ledger, so their cost is a
        // loss rather than inventory that came back.
        let disposal_loss = (non_sellable as i128)
            .checked_mul(cost as i128)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        contribution = contribution
            .checked_sub(disposal_loss)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        profit = profit
            .checked_add(contribution)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    }
    i128_to_i64(profit)
}

/// Checked `i128` -> `i64` narrowing; overflow -> `error.numeric_overflow`.
fn i128_to_i64(value: i128) -> AppResult<i64> {
    i64::try_from(value).map_err(|_| AppError::new("error.numeric_overflow"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // AUD-05: i128 -> i64 narrowing rejects overflow instead of clamping.
    #[test]
    fn i128_to_i64_rejects_overflow() {
        assert_eq!(i128_to_i64(0).unwrap(), 0);
        assert_eq!(i128_to_i64(i64::MAX as i128).unwrap(), i64::MAX);
        assert_eq!(i128_to_i64(i64::MIN as i128).unwrap(), i64::MIN);
        assert!(i128_to_i64(i64::MAX as i128 + 1).is_err());
        assert!(i128_to_i64(i64::MIN as i128 - 1).is_err());
        assert_eq!(
            i128_to_i64(i64::MAX as i128 + 1).unwrap_err().key,
            "error.numeric_overflow"
        );
    }
}
