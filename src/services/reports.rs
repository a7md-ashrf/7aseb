use crate::data::db::Db;
use crate::data::returns::ReturnFilter;
use crate::data::sales::{self as sales_repo, SaleFilter};
use crate::data::stock::{self as stock_repo, StockMovement};
use crate::data::{audit, products, returns as returns_repo, shifts, users};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::returns::Return;
use crate::domain::sale::{PaymentMethod, Sale, SaleStatus};
use crate::domain::shift::{Shift, ShiftSummary};
use crate::domain::user::{Actor, User};
use crate::platform::clock::{day_range_utc, format_datetime, now_ms};

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardStats {
    pub today_sales_count: i64,
    pub today_gross_minor: i64,
    pub today_tax_minor: i64,
    pub today_discount_minor: i64,
    pub today_refunds_count: i64,
    pub today_refund_total_minor: i64,
    pub active_shift: Option<Shift>,
    pub active_shift_expected_cash_minor: Option<i64>,
    pub low_stock_count: i64,
    pub total_products: i64,
    pub users_count: i64,
    pub ledger_mismatches: Vec<stock_repo::LedgerMismatch>,
}

pub fn dashboard(actor: &Actor, db: &Db) -> AppResult<DashboardStats> {
    crate::services::users::require_active_user(db, actor)?;
    let now = now_ms();
    let (from, to) = day_range_utc(now);
    let conn = db.lock()?;
    let (today_sales_count, today_gross_minor, today_tax_minor, today_discount_minor) =
        sales_repo::range_totals(&conn, from, to)?;
    let (today_refunds_count, today_refund_total_minor, _) =
        returns_repo::range_total(&conn, from, to)?;
    let active_shift = shifts::current_open(&conn)?;
    let active_shift_expected_cash_minor = match &active_shift {
        Some(shift) => Some(shifts::compute_expected_cash(&conn, shift.id)?),
        None => None,
    };
    Ok(DashboardStats {
        today_sales_count,
        today_gross_minor,
        today_tax_minor,
        today_discount_minor,
        today_refunds_count,
        today_refund_total_minor,
        active_shift,
        active_shift_expected_cash_minor,
        low_stock_count: products::low_stock_count(&conn)?,
        total_products: products::count(&conn, false)?,
        users_count: users::count_users(&conn)?,
        ledger_mismatches: stock_repo::ledger_mismatches(&conn)?,
    })
}

pub struct SalesReportFilter {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub cashier_id: Option<i64>,
    pub shift_id: Option<i64>,
    pub payment: Option<PaymentMethod>,
    pub status: Option<SaleStatus>,
    pub query: Option<String>,
    pub limit: i64,
}

pub fn sales_report(actor: &Actor, db: &Db, filter: SalesReportFilter) -> AppResult<Vec<Sale>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    sales_repo::list(
        &conn,
        &SaleFilter {
            from: filter.from,
            to: filter.to,
            cashier_id: filter.cashier_id,
            shift_id: filter.shift_id,
            payment: filter.payment,
            status: filter.status,
            query: filter.query,
            limit: filter.limit,
        },
    )
}

pub fn returns_report(actor: &Actor, db: &Db, filter: ReturnFilter) -> AppResult<Vec<Return>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    returns_repo::list(&conn, &filter)
}

pub fn shift_summaries(
    actor: &Actor,
    db: &Db,
    user_id: Option<i64>,
    limit: i64,
) -> AppResult<Vec<ShiftSummary>> {
    crate::services::shifts::summaries(db, actor, user_id, limit)
}

#[derive(Debug, Clone, PartialEq)]
pub struct InventoryReport {
    pub total_products: i64,
    pub total_units: i64,
    pub cost_value_minor: i64,
    pub retail_value_minor: i64,
}

pub fn inventory_report(actor: &Actor, db: &Db) -> AppResult<InventoryReport> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let (cost_value_minor, retail_value_minor, total_units) = products::valuation(&conn)?;
    Ok(InventoryReport {
        total_products: products::count(&conn, true)?,
        total_units,
        cost_value_minor,
        retail_value_minor,
    })
}

pub fn profit(actor: &Actor, db: &Db, from: i64, to: i64) -> AppResult<i64> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    sales_repo::profit_range(&conn, from, to)
}

pub fn movements(actor: &Actor, db: &Db, limit: i64) -> AppResult<Vec<StockMovement>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    stock_repo::list_recent(&conn, limit)
}

pub fn audit_events(
    actor: &Actor,
    db: &Db,
    filter: audit::AuditFilter,
) -> AppResult<Vec<audit::AuditEvent>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    audit::list(&conn, &filter)
}

pub fn auth_events(
    actor: &Actor,
    db: &Db,
    username: Option<&str>,
    limit: i64,
) -> AppResult<Vec<crate::data::audit::AuthEventRow>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    audit::list_auth_events(&conn, username, limit)
}

pub fn users_for_filter(actor: &Actor, db: &Db) -> AppResult<Vec<User>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    users::list(&conn)
}

// ---------------------------------------------------------------------------
// CSV exports
// ---------------------------------------------------------------------------

fn csv_escape(value: &str) -> String {
    // Prevent user-controlled text from becoming a spreadsheet formula.
    let value = if matches!(
        value.chars().next(),
        Some('=' | '+' | '-' | '@' | '\t' | '\r')
    ) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

fn csv_row(fields: &[String]) -> String {
    fields
        .iter()
        .map(|field| csv_escape(field))
        .collect::<Vec<_>>()
        .join(",")
}

fn with_bom(rows: Vec<String>) -> String {
    format!("\u{feff}{}\n", rows.join("\r\n"))
}

pub fn sales_csv(sales: &[Sale]) -> String {
    let mut rows = vec![csv_row(&[
        "رقم الفاتورة".into(),
        "التاريخ".into(),
        "المستخدم".into(),
        "الإجمالي قبل الضريبة".into(),
        "الخصم".into(),
        "الضريبة".into(),
        "الإجمالي".into(),
        "طريقة الدفع".into(),
        "الحالة".into(),
    ])];
    for sale in sales {
        rows.push(csv_row(&[
            sale.receipt_no.clone(),
            format_datetime(sale.created_at),
            sale.cashier_name.clone(),
            crate::domain::money::format_minor(sale.subtotal_minor),
            crate::domain::money::format_minor(sale.discount_total_minor),
            crate::domain::money::format_minor(sale.tax_total_minor),
            crate::domain::money::format_minor(sale.total_minor),
            sale.payment_method.as_str().to_string(),
            sale.status.as_str().to_string(),
        ]));
    }
    with_bom(rows)
}

pub fn returns_csv(returns: &[Return]) -> String {
    let mut rows = vec![csv_row(&[
        "رقم المرتجع".into(),
        "الفاتورة الأصلية".into(),
        "التاريخ".into(),
        "المستخدم".into(),
        "المبلغ".into(),
        "طريقة الاسترداد".into(),
        "السبب".into(),
    ])];
    for ret in returns {
        rows.push(csv_row(&[
            ret.return_no.clone(),
            ret.sale_receipt_no.clone(),
            format_datetime(ret.created_at),
            ret.processed_by_name.clone(),
            crate::domain::money::format_minor(ret.total_minor),
            ret.payment_method.as_str().to_string(),
            ret.reason.clone(),
        ]));
    }
    with_bom(rows)
}

pub fn inventory_csv(products: &[crate::domain::product::Product]) -> String {
    let mut rows = vec![csv_row(&[
        "SKU".into(),
        "الباركود".into(),
        "الاسم".into(),
        "التصنيف".into(),
        "سعر البيع".into(),
        "سعر الخصم".into(),
        "التكلفة".into(),
        "المخزون".into(),
        "حد الطلب".into(),
        "نشط".into(),
    ])];
    for product in products {
        rows.push(csv_row(&[
            product.sku.clone(),
            product.barcode.clone().unwrap_or_default(),
            product.name.clone(),
            product.category_name.clone().unwrap_or_default(),
            crate::domain::money::format_minor(product.price_minor),
            product
                .discount_price_minor
                .map(crate::domain::money::format_minor)
                .unwrap_or_default(),
            crate::domain::money::format_minor(product.cost_minor),
            product.stock_qty.to_string(),
            product.reorder_level.to_string(),
            if product.is_active { "1" } else { "0" }.to_string(),
        ]));
    }
    with_bom(rows)
}

pub fn shifts_csv(summaries: &[ShiftSummary]) -> String {
    let mut rows = vec![csv_row(&[
        "الوردية".into(),
        "المستخدم".into(),
        "البداية".into(),
        "النهاية".into(),
        "النقد الافتتاحي".into(),
        "مبيعات نقدية".into(),
        "مبيعات بطاقة".into(),
        "مرتجعات نقدية".into(),
        "المتوقع".into(),
        "المعدود".into(),
        "الفرق".into(),
        "الحالة".into(),
    ])];
    for summary in summaries {
        let shift = &summary.shift;
        rows.push(csv_row(&[
            shift.id.to_string(),
            shift.user_name.clone(),
            format_datetime(shift.started_at),
            shift.ended_at.map(format_datetime).unwrap_or_default(),
            crate::domain::money::format_minor(shift.opening_float_minor),
            crate::domain::money::format_minor(summary.cash_sales_minor),
            crate::domain::money::format_minor(summary.card_sales_minor),
            crate::domain::money::format_minor(summary.cash_refunds_minor),
            crate::domain::money::format_minor(summary.expected_cash_minor),
            summary
                .counted_cash_minor
                .map(crate::domain::money::format_minor)
                .unwrap_or_default(),
            summary
                .variance_minor
                .map(crate::domain::money::format_minor)
                .unwrap_or_default(),
            if shift.is_open {
                "مفتوحة"
            } else {
                "مغلقة"
            }
            .to_string(),
        ]));
    }
    with_bom(rows)
}

pub fn write_export(path: &std::path::Path, contents: &str) -> AppResult<()> {
    std::fs::write(path, contents)
        .map_err(|e| AppError::with_detail("error.export_failed", e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_escapes_commas_and_quotes() {
        assert_eq!(csv_escape("hello"), "hello");
        assert_eq!(csv_escape("hello,world"), "\"hello,world\"");
        assert_eq!(csv_escape("a\"b"), "\"a\"\"b\"");
        assert_eq!(csv_escape("=1+1"), "'=1+1");
        assert_eq!(csv_escape("-2.50"), "'-2.50");
    }
}
