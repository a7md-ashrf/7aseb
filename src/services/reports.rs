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
    /// Gross minus refunded amounts (reconciled with sale lines).
    pub today_net_minor: i64,
    pub today_net_tax_minor: i64,
    pub today_tax_minor: i64,
    pub today_discount_minor: i64,
    pub today_refunds_count: i64,
    pub today_refund_total_minor: i64,
    pub today_debt_cash_collections_minor: i64,
    pub today_debt_card_collections_minor: i64,
    pub total_outstanding_debt_minor: i64,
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
    let cashier = crate::services::users::scoped_report_user(&conn, actor, None)?;
    let (today_sales_count, today_gross_minor, today_tax_minor, today_discount_minor) =
        sales_repo::range_totals(&conn, from, to, cashier)?;
    let (today_net_minor, today_net_tax_minor) = sales_repo::net_totals(&conn, from, to, cashier)?;
    let (today_refunds_count, today_refund_total_minor, _) =
        returns_repo::range_total(&conn, from, to, cashier)?;
    let (today_debt_cash_collections_minor, today_debt_card_collections_minor) =
        crate::data::debts::collections_range(&conn, from, to, cashier)?;
    let total_outstanding_debt_minor = match cashier {
        Some(user_id) => conn
            .query_row(
                "SELECT COALESCE(CAST(SUM(outstanding_minor) AS INTEGER), 0)
                 FROM debts WHERE created_by = ?1",
                [user_id],
                |row| row.get(0),
            )
            .map_err(AppError::from)?,
        None => crate::data::debts::total_outstanding(&conn, None)?,
    };
    let active_shift = shifts::current_open(&conn)?;
    let active_shift_expected_cash_minor = match &active_shift {
        Some(shift) => Some(shifts::compute_expected_cash(&conn, shift.id)?),
        None => None,
    };
    Ok(DashboardStats {
        today_sales_count,
        today_gross_minor,
        today_net_minor,
        today_net_tax_minor,
        today_tax_minor,
        today_discount_minor,
        today_refunds_count,
        today_refund_total_minor,
        today_debt_cash_collections_minor,
        today_debt_card_collections_minor,
        total_outstanding_debt_minor,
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
    let cashier_id = crate::services::users::scoped_report_user(&conn, actor, filter.cashier_id)?;
    sales_repo::list(
        &conn,
        &SaleFilter {
            from: filter.from,
            to: filter.to,
            cashier_id,
            shift_id: filter.shift_id,
            payment: filter.payment,
            status: filter.status,
            query: filter.query,
            refundable_only: false,
            limit: filter.limit,
        },
    )
}

pub fn sale_detail(
    actor: &Actor,
    db: &Db,
    sale_id: i64,
) -> AppResult<crate::domain::sale::SaleDetail> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let current = users::verify_actor(&conn, actor)?;
    let detail =
        sales_repo::detail(&conn, sale_id)?.ok_or_else(|| AppError::new("error.sale_missing"))?;
    if !current.role.is_admin() && detail.sale.cashier_id != current.id {
        return Err(AppError::new("error.access_denied"));
    }
    Ok(detail)
}

pub fn returns_report(actor: &Actor, db: &Db, filter: ReturnFilter) -> AppResult<Vec<Return>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let cashier_id = crate::services::users::scoped_report_user(&conn, actor, filter.cashier_id)?;
    let mut filter = filter;
    filter.cashier_id = cashier_id;
    returns_repo::list(&conn, &filter)
}

pub fn shift_summaries(
    actor: &Actor,
    db: &Db,
    user_id: Option<i64>,
    from: i64,
    to: i64,
    limit: i64,
) -> AppResult<Vec<ShiftSummary>> {
    crate::services::shifts::summaries(db, actor, user_id, from, to, limit)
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

pub fn profit(
    actor: &Actor,
    db: &Db,
    from: i64,
    to: i64,
    cashier_id: Option<i64>,
) -> AppResult<i64> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let cashier_id = crate::services::users::scoped_report_user(&conn, actor, cashier_id)?;
    sales_repo::profit_range(&conn, from, to, cashier_id)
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
    let actor_id = crate::services::users::scoped_report_user(&conn, actor, filter.actor_id)?;
    let mut filter = filter;
    filter.actor_id = actor_id;
    audit::list(&conn, &filter)
}

pub fn auth_events(
    actor: &Actor,
    db: &Db,
    filter: &audit::AuthEventFilter,
) -> AppResult<Vec<audit::AuthEventRow>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let actor_id = crate::services::users::scoped_report_user(&conn, actor, filter.actor_id)?;
    let mut filter = filter.clone();
    filter.actor_id = actor_id;
    audit::list_auth_events(&conn, &filter)
}

pub fn users_for_filter(actor: &Actor, db: &Db) -> AppResult<Vec<User>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let current = users::verify_actor(&conn, actor)?;
    if !current.role.is_admin() {
        return Ok(Vec::new());
    }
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

/// Numeric fields still need quoting when they contain thousands separators,
/// but must NOT be prefixed with `'` (that would turn numbers into text).
fn csv_number(value: String) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

fn csv_amount(minor: i64) -> String {
    csv_number(crate::domain::money::format_minor(minor))
}

fn csv_joined(fields: Vec<String>) -> String {
    fields.join(",")
}

fn with_bom(rows: Vec<String>) -> String {
    format!("\u{feff}{}\n", rows.join("\r\n"))
}

pub fn sales_csv(sales: &[Sale]) -> String {
    let mut rows = vec![csv_row(&[
        "رقم الفاتورة".into(),
        "التاريخ".into(),
        "المستخدم".into(),
        "الأساس بعد الخصم".into(),
        "الخصم".into(),
        "الضريبة".into(),
        "الإجمالي".into(),
        "طريقة الدفع".into(),
        "الحالة".into(),
    ])];
    for sale in sales {
        rows.push(csv_joined(vec![
            csv_escape(&sale.receipt_no),
            csv_escape(&format_datetime(sale.created_at)),
            csv_escape(&sale.cashier_name),
            csv_amount(sale.subtotal_minor),
            csv_amount(sale.discount_total_minor),
            csv_amount(sale.tax_total_minor),
            csv_amount(sale.total_minor),
            csv_escape(sale.payment_method.as_str()),
            csv_escape(sale.status.as_str()),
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
        rows.push(csv_joined(vec![
            csv_escape(&ret.return_no),
            csv_escape(&ret.sale_receipt_no),
            csv_escape(&format_datetime(ret.created_at)),
            csv_escape(&ret.processed_by_name),
            csv_amount(ret.total_minor),
            csv_escape(ret.payment_method.as_str()),
            csv_escape(&ret.reason),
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
        rows.push(csv_joined(vec![
            csv_escape(&product.sku),
            csv_escape(product.barcode.as_deref().unwrap_or_default()),
            csv_escape(&product.name),
            csv_escape(product.category_name.as_deref().unwrap_or_default()),
            csv_amount(product.price_minor),
            product
                .discount_price_minor
                .map(csv_amount)
                .unwrap_or_default(),
            csv_amount(product.cost_minor),
            csv_number(product.stock_qty.to_string()),
            csv_number(product.reorder_level.to_string()),
            csv_number(if product.is_active { "1" } else { "0" }.to_string()),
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
        "مبيعات آجلة".into(),
        "تحصيل ديون نقدي".into(),
        "تحصيل ديون ببطاقة".into(),
        "تخفيض الدين".into(),
        "مرتجعات نقدية".into(),
        "المتوقع".into(),
        "المعدود".into(),
        "الفرق".into(),
        "الحالة".into(),
    ])];
    for summary in summaries {
        let shift = &summary.shift;
        rows.push(csv_joined(vec![
            csv_number(shift.id.to_string()),
            csv_escape(&shift.user_name),
            csv_escape(&format_datetime(shift.started_at)),
            csv_escape(&shift.ended_at.map(format_datetime).unwrap_or_default()),
            csv_amount(shift.opening_cash_snapshot_minor),
            csv_amount(summary.cash_sales_minor),
            csv_amount(summary.card_sales_minor),
            csv_amount(summary.credit_sales_minor),
            csv_amount(summary.debt_cash_collections_minor),
            csv_amount(summary.debt_card_collections_minor),
            csv_amount(summary.debt_return_reductions_minor),
            csv_amount(summary.cash_refunds_minor),
            csv_amount(summary.expected_cash_minor),
            summary
                .counted_cash_minor
                .map(csv_amount)
                .unwrap_or_default(),
            summary.variance_minor.map(csv_amount).unwrap_or_default(),
            csv_escape(if shift.is_open {
                "مفتوحة"
            } else {
                "مغلقة"
            }),
        ]));
    }
    with_bom(rows)
}

pub fn debts_csv(debts: &[crate::domain::debt::DebtSummary]) -> String {
    let mut rows = vec![csv_row(&[
        "الفاتورة".into(),
        "العميل".into(),
        "أصل الدين".into(),
        "الدفعة الابتدائية".into(),
        "الرصيد الابتدائي".into(),
        "الرصيد الحالي".into(),
        "الحالة".into(),
        "تاريخ الاستحقاق".into(),
    ])];
    for debt in debts {
        rows.push(csv_joined(vec![
            csv_number(debt.sale_id.to_string()),
            csv_escape(&debt.customer_name),
            csv_amount(debt.principal_minor),
            csv_amount(debt.initial_payment_minor),
            csv_amount(debt.initial_outstanding_minor),
            csv_amount(debt.outstanding_minor),
            csv_escape(debt.status.as_str()),
            csv_escape(&debt.due_at.map(format_datetime).unwrap_or_default()),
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
        // Numeric fields keep their numeric meaning, including negatives.
        assert_eq!(csv_number("-2.50".to_string()), "-2.50");
        assert_eq!(csv_amount(-250), "-3");
        assert_eq!(csv_number("1,234.56".to_string()), "\"1,234.56\"");
    }
}
