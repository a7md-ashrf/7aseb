use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::returns::{
    Return, ReturnDetail, ReturnItem, ReturnSettlement, ReturnSettlementKind,
};
use crate::domain::sale::PaymentMethod;

const RETURN_COLUMNS: &str = "r.id, r.return_no, r.sale_id, s.receipt_no, r.shift_id,
    r.processed_by, u.display_name, r.reason, r.total_minor, r.payment_method,
    r.note, r.created_at";

fn map_return(row: &rusqlite::Row<'_>) -> rusqlite::Result<Return> {
    Ok(Return {
        id: row.get(0)?,
        return_no: row.get(1)?,
        sale_id: row.get(2)?,
        sale_receipt_no: row.get(3)?,
        shift_id: row.get(4)?,
        processed_by: row.get(5)?,
        processed_by_name: row.get(6)?,
        reason: row.get(7)?,
        total_minor: row.get(8)?,
        payment_method: PaymentMethod::parse(&row.get::<_, String>(9)?).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                9,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "invalid return payment method",
                )),
            )
        })?,
        note: row.get(10)?,
        created_at: row.get(11)?,
    })
}

fn base_select() -> String {
    format!(
        "SELECT {RETURN_COLUMNS} FROM returns r
         JOIN sales s ON s.id = r.sale_id
         JOIN users u ON u.id = r.processed_by"
    )
}

pub struct ReturnInsert<'a> {
    pub return_no: &'a str,
    pub sale_id: i64,
    pub shift_id: i64,
    pub processed_by: i64,
    pub reason: &'a str,
    pub total_minor: i64,
    pub payment_method: PaymentMethod,
    pub note: Option<&'a str>,
    pub created_at: i64,
}

pub fn insert(conn: &Connection, r: &ReturnInsert<'_>) -> AppResult<i64> {
    conn.execute(
        "INSERT INTO returns(
            return_no, sale_id, shift_id, processed_by,
            reason, total_minor, payment_method, note, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            r.return_no,
            r.sale_id,
            r.shift_id,
            r.processed_by,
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
    disposition: crate::domain::returns::ReturnDisposition,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO return_items(return_id, sale_item_id, quantity, refund_amount_minor, disposition)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            return_id,
            sale_item_id,
            quantity,
            refund_amount_minor,
            disposition.as_str()
        ],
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

pub fn items(conn: &Connection, return_id: i64) -> AppResult<Vec<ReturnItem>> {
    let mut stmt = conn
        .prepare(
            "SELECT ri.id, ri.return_id, ri.sale_item_id, si.original_product_id, si.name_snapshot,
                    ri.quantity, ri.refund_amount_minor, ri.disposition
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
                disposition: {
                    let value: String = row.get(7)?;
                    crate::domain::returns::ReturnDisposition::parse(&value).ok_or_else(|| {
                        rusqlite::Error::FromSqlConversionFailure(
                            7,
                            rusqlite::types::Type::Text,
                            Box::new(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                "invalid return disposition",
                            )),
                        )
                    })?
                },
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
    let settlements = settlements(conn, id)?;
    Ok(Some(ReturnDetail {
        ret,
        items,
        settlements,
    }))
}

pub fn insert_settlement(
    conn: &Connection,
    return_id: i64,
    kind: ReturnSettlementKind,
    amount_minor: i64,
    debt_ledger_entry_id: Option<i64>,
) -> AppResult<()> {
    if amount_minor <= 0 {
        return Err(AppError::new("error.refund_zero"));
    }
    conn.execute(
        "INSERT INTO return_settlements(return_id, kind, amount_minor, debt_ledger_entry_id)
         VALUES (?1, ?2, ?3, ?4)",
        params![return_id, kind.as_str(), amount_minor, debt_ledger_entry_id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn settlements(conn: &Connection, return_id: i64) -> AppResult<Vec<ReturnSettlement>> {
    let mut stmt = conn
        .prepare(
            "SELECT id, return_id, kind, amount_minor, debt_ledger_entry_id
             FROM return_settlements WHERE return_id = ?1 ORDER BY id",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([return_id], |row| {
            let kind_text = row.get::<_, String>(2)?;
            let Some(kind) = ReturnSettlementKind::parse(&kind_text) else {
                return Err(rusqlite::Error::FromSqlConversionFailure(
                    2,
                    rusqlite::types::Type::Text,
                    Box::new(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "invalid return settlement kind",
                    )),
                ));
            };
            Ok(ReturnSettlement {
                id: row.get(0)?,
                return_id: row.get(1)?,
                kind,
                amount_minor: row.get(3)?,
                debt_ledger_entry_id: row.get(4)?,
            })
        })
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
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
              JOIN sale_items si ON si.id = ri.sale_item_id WHERE si.original_product_id = ?{})",
            args.len()
        ));
    }
    sql.push_str(" ORDER BY r.created_at DESC, r.id DESC");
    if filter.limit > 0 {
        args.push(filter.limit.clamp(1, 2000).into());
        sql.push_str(&format!(" LIMIT ?{}", args.len()));
    }
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), map_return)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn range_total(
    conn: &Connection,
    from: i64,
    to: i64,
    cashier_id: Option<i64>,
) -> AppResult<(i64, i64, i64)> {
    // `cashier_id` filters `r.processed_by`, matching `ReturnFilter.cashier_id`.
    let (cashier_clause, params): (&str, Vec<rusqlite::types::Value>) = match cashier_id {
        Some(id) => (
            " AND r.processed_by = ?3",
            vec![from.into(), to.into(), id.into()],
        ),
        None => ("", vec![from.into(), to.into()]),
    };
    let (count, total): (i64, i64) = conn
        .query_row(
            &format!(
                "SELECT COUNT(*), COALESCE(CAST(SUM(r.total_minor) AS INTEGER), 0)
                 FROM returns r WHERE r.created_at >= ?1 AND r.created_at < ?2{cashier_clause}"
            ),
            rusqlite::params_from_iter(params.iter()),
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(AppError::from)?;
    let cash: i64 = conn
        .query_row(
            &format!(
                "SELECT COALESCE(CAST(SUM(rs.amount_minor) AS INTEGER), 0)
                 FROM return_settlements rs JOIN returns r ON r.id = rs.return_id
                 WHERE rs.kind = 'cash' AND r.created_at >= ?1 AND r.created_at < ?2{cashier_clause}"
            ),
            rusqlite::params_from_iter(params.iter()),
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    Ok((count, total, cash))
}
