use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::returns::{Return, ReturnDetail, ReturnItem};
use crate::domain::sale::PaymentMethod;

const RETURN_COLUMNS: &str = "r.id, r.return_no, r.sale_id, s.receipt_no, r.shift_id,
    r.processed_by, u.display_name, r.approved_by, a.display_name, r.approval_reason,
    r.reason, r.total_minor, r.payment_method, r.note, r.created_at";

fn map_return(row: &rusqlite::Row<'_>) -> rusqlite::Result<Return> {
    Ok(Return {
        id: row.get(0)?,
        return_no: row.get(1)?,
        sale_id: row.get(2)?,
        sale_receipt_no: row.get(3)?,
        shift_id: row.get(4)?,
        processed_by: row.get(5)?,
        processed_by_name: row.get(6)?,
        approved_by: row.get(7)?,
        approved_by_name: row.get(8)?,
        approval_reason: row.get(9)?,
        reason: row.get(10)?,
        total_minor: row.get(11)?,
        payment_method: PaymentMethod::parse(&row.get::<_, String>(12)?),
        note: row.get(13)?,
        created_at: row.get(14)?,
    })
}

fn base_select() -> String {
    format!(
        "SELECT {RETURN_COLUMNS} FROM returns r
         JOIN sales s ON s.id = r.sale_id
         JOIN users u ON u.id = r.processed_by
         LEFT JOIN users a ON a.id = r.approved_by"
    )
}

pub struct ReturnInsert<'a> {
    pub return_no: &'a str,
    pub sale_id: i64,
    pub shift_id: i64,
    pub processed_by: i64,
    pub approved_by: Option<i64>,
    pub approval_reason: Option<&'a str>,
    pub reason: &'a str,
    pub total_minor: i64,
    pub payment_method: PaymentMethod,
    pub note: Option<&'a str>,
    pub created_at: i64,
}

pub fn insert(conn: &Connection, r: &ReturnInsert<'_>) -> AppResult<i64> {
    conn.execute(
        "INSERT INTO returns(
            return_no, sale_id, shift_id, processed_by, approved_by, approval_reason,
            reason, total_minor, payment_method, note, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            r.return_no,
            r.sale_id,
            r.shift_id,
            r.processed_by,
            r.approved_by,
            r.approval_reason,
            r.reason,
            r.total_minor,
            r.payment_method.as_str(),
            r.note,
            r.created_at,
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn insert_item(
    conn: &Connection,
    return_id: i64,
    sale_item_id: i64,
    quantity: i64,
    refund_amount_minor: i64,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO return_items(return_id, sale_item_id, quantity, refund_amount_minor)
         VALUES (?1, ?2, ?3, ?4)",
        params![return_id, sale_item_id, quantity, refund_amount_minor],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn find_by_id(conn: &Connection, id: i64) -> AppResult<Option<Return>> {
    let sql = format!("{} WHERE r.id = ?1", base_select());
    conn.query_row(&sql, [id], map_return)
        .optional()
        .map_err(AppError::from)
}

pub fn find_by_no(conn: &Connection, return_no: &str) -> AppResult<Option<Return>> {
    let sql = format!("{} WHERE r.return_no = ?1", base_select());
    conn.query_row(&sql, [return_no.trim()], map_return)
        .optional()
        .map_err(AppError::from)
}

pub fn items(conn: &Connection, return_id: i64) -> AppResult<Vec<ReturnItem>> {
    let mut stmt = conn
        .prepare(
            "SELECT ri.id, ri.return_id, ri.sale_item_id, si.product_id, si.name_snapshot,
                    ri.quantity, ri.refund_amount_minor
             FROM return_items ri JOIN sale_items si ON si.id = ri.sale_item_id
             WHERE ri.return_id = ?1 ORDER BY ri.id",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([return_id], |row| {
            Ok(ReturnItem {
                id: row.get(0)?,
                return_id: row.get(1)?,
                sale_item_id: row.get(2)?,
                product_id: row.get(3)?,
                product_name: row.get(4)?,
                quantity: row.get(5)?,
                refund_amount_minor: row.get(6)?,
            })
        })
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn detail(conn: &Connection, id: i64) -> AppResult<Option<ReturnDetail>> {
    let Some(ret) = find_by_id(conn, id)? else {
        return Ok(None);
    };
    let items = items(conn, id)?;
    Ok(Some(ReturnDetail { ret, items }))
}

#[derive(Clone)]
pub struct ReturnFilter {
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub shift_id: Option<i64>,
    pub cashier_id: Option<i64>,
    pub product_id: Option<i64>,
    pub limit: i64,
}

pub fn list(conn: &Connection, filter: &ReturnFilter) -> AppResult<Vec<Return>> {
    let mut sql = format!("{} WHERE 1=1", base_select());
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(from) = filter.from {
        args.push(from.into());
        sql.push_str(&format!(" AND r.created_at >= ?{}", args.len()));
    }
    if let Some(to) = filter.to {
        args.push(to.into());
        sql.push_str(&format!(" AND r.created_at < ?{}", args.len()));
    }
    if let Some(shift_id) = filter.shift_id {
        args.push(shift_id.into());
        sql.push_str(&format!(" AND r.shift_id = ?{}", args.len()));
    }
    if let Some(cashier_id) = filter.cashier_id {
        args.push(cashier_id.into());
        sql.push_str(&format!(" AND r.processed_by = ?{}", args.len()));
    }
    if let Some(product_id) = filter.product_id {
        args.push(product_id.into());
        sql.push_str(&format!(
            " AND r.id IN (SELECT ri.return_id FROM return_items ri
              JOIN sale_items si ON si.id = ri.sale_item_id WHERE si.product_id = ?{})",
            args.len()
        ));
    }
    args.push(filter.limit.clamp(1, 2000).into());
    sql.push_str(&format!(
        " ORDER BY r.created_at DESC, r.id DESC LIMIT ?{}",
        args.len()
    ));
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), map_return)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn range_total(conn: &Connection, from: i64, to: i64) -> AppResult<(i64, i64, i64)> {
    conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(total_minor), 0),
                COALESCE(SUM(CASE WHEN payment_method='cash' THEN total_minor ELSE 0 END), 0)
         FROM returns WHERE created_at >= ?1 AND created_at < ?2",
        params![from, to],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
    .map_err(AppError::from)
}

pub fn for_sale(conn: &Connection, sale_id: i64) -> AppResult<Vec<Return>> {
    let sql = format!(
        "{} WHERE r.sale_id = ?1 ORDER BY r.created_at DESC",
        base_select()
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map([sale_id], map_return)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}
