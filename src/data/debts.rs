use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::debt::{
    DebtCustomer, DebtDetail, DebtEntryType, DebtFilter, DebtLedgerEntry, DebtStatus, DebtSummary,
};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::sale::PaymentMethod;
use crate::domain::text::normalize_search;

fn invalid<T>(column: usize, message: &'static str) -> rusqlite::Result<T> {
    Err(rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            message,
        )),
    ))
}

fn map_customer(row: &rusqlite::Row<'_>) -> rusqlite::Result<DebtCustomer> {
    Ok(DebtCustomer {
        id: row.get(0)?,
        linked_user_id: row.get(1)?,
        name: row.get(2)?,
        normalized_name: row.get(3)?,
        note: row.get(4)?,
        merged_into_id: row.get(5)?,
    })
}

pub fn find_customer(conn: &Connection, id: i64) -> AppResult<Option<DebtCustomer>> {
    conn.query_row(
        "SELECT id, linked_user_id, name, normalized_name, note, merged_into_id FROM debt_customers WHERE id = ?1",
        [id],
        map_customer,
    )
    .optional()
    .map_err(AppError::from)
}

pub fn find_customer_for_user(conn: &Connection, user_id: i64) -> AppResult<Option<DebtCustomer>> {
    conn.query_row(
        "SELECT id, linked_user_id, name, normalized_name, note, merged_into_id
         FROM debt_customers WHERE linked_user_id = ?1",
        [user_id],
        map_customer,
    )
    .optional()
    .map_err(AppError::from)
}

pub fn list_customers(conn: &Connection, query: &str) -> AppResult<Vec<DebtCustomer>> {
    let normalized = normalize_search(query);
    let mut stmt = conn
        .prepare(
            "SELECT id, linked_user_id, name, normalized_name, note, merged_into_id
             FROM debt_customers
             WHERE merged_into_id IS NULL
               AND (?1 = '' OR normalized_name LIKE ?2 ESCAPE '\\')
             ORDER BY name LIMIT 500",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map(
            params![normalized, crate::domain::text::like_contains(&normalized)],
            map_customer,
        )
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn create_customer(
    conn: &Connection,
    linked_user_id: Option<i64>,
    name: &str,
    note: Option<&str>,
    actor_id: i64,
    now: i64,
) -> AppResult<i64> {
    let name = name.trim();
    let count = name.chars().count();
    if count == 0 || count > 80 {
        return Err(AppError::new("error.customer_name"));
    }
    let normalized_name = normalize_search(name);
    if normalized_name.is_empty() {
        return Err(AppError::new("error.customer_name"));
    }
    conn.execute(
        "INSERT INTO debt_customers(linked_user_id, name, normalized_name, note, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![linked_user_id, name, normalized_name, note, actor_id, now],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn list_customers_with_balance(
    conn: &Connection,
    query: &str,
) -> AppResult<Vec<(DebtCustomer, i64)>> {
    let normalized = normalize_search(query);
    let mut stmt = conn
        .prepare(
            "WITH RECURSIVE members(root, id) AS (
                 SELECT id, id FROM debt_customers WHERE merged_into_id IS NULL
                 UNION ALL
                 SELECT m.root, c.id
                 FROM debt_customers c JOIN members m ON c.merged_into_id = m.id
             )
             SELECT c.id, c.linked_user_id, c.name, c.normalized_name, c.note,
                    c.merged_into_id, COALESCE(SUM(d.outstanding_minor), 0)
             FROM debt_customers c
             LEFT JOIN members m ON m.root = c.id
             LEFT JOIN debts d ON d.customer_id = m.id
             WHERE c.merged_into_id IS NULL
             GROUP BY c.id ORDER BY c.name LIMIT 500",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                DebtCustomer {
                    id: row.get(0)?,
                    linked_user_id: row.get(1)?,
                    name: row.get(2)?,
                    normalized_name: row.get(3)?,
                    note: row.get(4)?,
                    merged_into_id: row.get(5)?,
                },
                row.get::<_, i64>(6)?,
            ))
        })
        .map_err(AppError::from)?;
    let mut result = Vec::new();
    for row in rows {
        let item = row.map_err(AppError::from)?;
        if normalized.is_empty() || item.0.normalized_name.contains(&normalized) {
            result.push(item);
        }
    }
    Ok(result)
}

pub fn rename_customer(conn: &Connection, id: i64, name: &str) -> AppResult<()> {
    let name = name.trim();
    let count = name.chars().count();
    if count == 0 || count > 80 {
        return Err(AppError::new("error.customer_name"));
    }
    let normalized = normalize_search(name);
    if normalized.is_empty() {
        return Err(AppError::new("error.customer_name"));
    }
    let changed = conn
        .execute(
            "UPDATE debt_customers SET name = ?1, normalized_name = ?2
             WHERE id = ?3 AND merged_into_id IS NULL",
            params![name, normalized, id],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.customer_missing"));
    }
    Ok(())
}

pub fn merge_customers(conn: &Connection, source_id: i64, target_id: i64) -> AppResult<usize> {
    if source_id == target_id {
        return Err(AppError::new("error.customer_merge_invalid"));
    }
    let source =
        find_customer(conn, source_id)?.ok_or_else(|| AppError::new("error.customer_missing"))?;
    let target =
        find_customer(conn, target_id)?.ok_or_else(|| AppError::new("error.customer_missing"))?;
    if source.merged_into_id.is_some() || target.merged_into_id.is_some() {
        return Err(AppError::new("error.customer_merge_invalid"));
    }
    let affected: i64 = conn
        .query_row(
            "WITH RECURSIVE members(id) AS (
                 SELECT ?1
                 UNION ALL
                 SELECT c.id FROM debt_customers c JOIN members m ON c.merged_into_id = m.id
             )
             SELECT COUNT(*) FROM debts WHERE customer_id IN (SELECT id FROM members)",
            [source_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    // Identity alias only: debts and ledger entries keep their original origin.
    conn.execute(
        "UPDATE debt_customers SET merged_into_id = ?1 WHERE id = ?2",
        params![target_id, source_id],
    )
    .map_err(AppError::from)?;
    Ok(affected as usize)
}

pub fn customer_statement(
    conn: &Connection,
    customer_id: i64,
) -> AppResult<(DebtCustomer, Vec<DebtSummary>, Vec<DebtLedgerEntry>)> {
    let mut customer =
        find_customer(conn, customer_id)?.ok_or_else(|| AppError::new("error.customer_missing"))?;
    while let Some(target) = customer.merged_into_id {
        customer =
            find_customer(conn, target)?.ok_or_else(|| AppError::new("error.customer_missing"))?;
    }
    let mut stmt = conn
        .prepare(
            "WITH RECURSIVE members(id) AS (
                 SELECT ?1
                 UNION ALL
                 SELECT c.id FROM debt_customers c JOIN members m ON c.merged_into_id = m.id
             )
             SELECT id FROM members",
        )
        .map_err(AppError::from)?;
    let ids = stmt
        .query_map([customer.id], |row| row.get::<_, i64>(0))
        .map_err(AppError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from)?;
    let mut debt_rows = Vec::new();
    let mut ledger_entries = Vec::new();
    for id in ids {
        let filter = DebtFilter {
            customer_id: Some(id),
            limit: 0,
            ..DebtFilter::default()
        };
        for debt in list(conn, &filter)? {
            ledger_entries.extend(ledger_entries_for_debt(conn, debt.id)?);
            debt_rows.push(debt);
        }
    }
    debt_rows.sort_by_key(|debt| (std::cmp::Reverse(debt.created_at), debt.id));
    ledger_entries.sort_by_key(|entry| (entry.created_at, entry.id));
    Ok((customer, debt_rows, ledger_entries))
}

const DEBT_COLUMNS: &str = "id, sale_id, customer_id, customer_name_snapshot, principal_minor,
    initial_payment_minor, initial_outstanding_minor, outstanding_minor, status,
    created_by, shift_id, created_at, due_at, note";

fn map_debt(row: &rusqlite::Row<'_>) -> rusqlite::Result<DebtSummary> {
    let status_text = row.get::<_, String>(8)?;
    let Some(status) = DebtStatus::parse(&status_text) else {
        return invalid(8, "invalid debt status");
    };
    Ok(DebtSummary {
        id: row.get(0)?,
        sale_id: row.get(1)?,
        customer_id: row.get(2)?,
        customer_name: row.get(3)?,
        principal_minor: row.get(4)?,
        initial_payment_minor: row.get(5)?,
        initial_outstanding_minor: row.get(6)?,
        outstanding_minor: row.get(7)?,
        status,
        created_by: row.get(9)?,
        shift_id: row.get(10)?,
        created_at: row.get(11)?,
        due_at: row.get(12)?,
        note: row.get(13)?,
    })
}

pub fn find_by_sale(conn: &Connection, sale_id: i64) -> AppResult<Option<DebtSummary>> {
    let sql = format!("SELECT {DEBT_COLUMNS} FROM debts WHERE sale_id = ?1");
    conn.query_row(&sql, [sale_id], map_debt)
        .optional()
        .map_err(AppError::from)
}

pub fn find_by_operation(
    conn: &Connection,
    actor_id: i64,
    operation_id: &str,
) -> AppResult<Option<DebtSummary>> {
    let sql = format!(
        "SELECT {DEBT_COLUMNS} FROM debts
         WHERE created_by = ?1 AND client_operation_id = ?2"
    );
    conn.query_row(&sql, params![actor_id, operation_id], map_debt)
        .optional()
        .map_err(AppError::from)
}

pub fn find(conn: &Connection, id: i64) -> AppResult<Option<DebtSummary>> {
    let sql = format!("SELECT {DEBT_COLUMNS} FROM debts WHERE id = ?1");
    conn.query_row(&sql, [id], map_debt)
        .optional()
        .map_err(AppError::from)
}

#[allow(clippy::too_many_arguments)]
pub fn insert_debt(
    conn: &Connection,
    sale_id: i64,
    customer_id: i64,
    customer_name: &str,
    principal_minor: i64,
    initial_payment_minor: i64,
    initial_outstanding_minor: i64,
    actor_id: i64,
    shift_id: i64,
    now: i64,
    due_at: Option<i64>,
    note: Option<&str>,
    client_operation_id: &str,
) -> AppResult<i64> {
    if principal_minor <= 0
        || initial_payment_minor < 0
        || initial_payment_minor >= principal_minor
        || initial_outstanding_minor != principal_minor - initial_payment_minor
    {
        return Err(AppError::new("error.debt_invalid"));
    }
    let status = DebtStatus::for_balance(principal_minor, initial_outstanding_minor);
    conn.execute(
        "INSERT INTO debts(
            sale_id, customer_id, customer_name_snapshot, principal_minor,
            initial_payment_minor, initial_outstanding_minor, outstanding_minor, status,
            created_by, shift_id, created_at, due_at, note, client_operation_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            sale_id,
            customer_id,
            customer_name,
            principal_minor,
            initial_payment_minor,
            initial_outstanding_minor,
            status.as_str(),
            actor_id,
            shift_id,
            now,
            due_at,
            note,
            client_operation_id
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

#[allow(clippy::too_many_arguments)]
pub fn insert_entry(
    conn: &Connection,
    debt_id: i64,
    entry_type: DebtEntryType,
    amount_minor: i64,
    balance_after_minor: i64,
    payment_method: Option<PaymentMethod>,
    cash_received_minor: Option<i64>,
    change_minor: Option<i64>,
    return_id: Option<i64>,
    actor_id: i64,
    shift_id: i64,
    now: i64,
    client_operation_id: Option<&str>,
) -> AppResult<i64> {
    if amount_minor <= 0 || balance_after_minor < 0 {
        return Err(AppError::new("error.debt_invalid"));
    }
    conn.execute(
        "INSERT INTO debt_ledger_entries(
            debt_id, entry_type, amount_minor, balance_after_minor, payment_method,
            cash_received_minor, change_minor, return_id, actor_id, shift_id, created_at,
            client_operation_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            debt_id,
            entry_type.as_str(),
            amount_minor,
            balance_after_minor,
            payment_method.map(PaymentMethod::as_str),
            cash_received_minor,
            change_minor,
            return_id,
            actor_id,
            shift_id,
            now,
            client_operation_id
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn set_outstanding(
    conn: &Connection,
    debt_id: i64,
    principal_minor: i64,
    outstanding_minor: i64,
) -> AppResult<()> {
    if outstanding_minor < 0 || outstanding_minor > principal_minor {
        return Err(AppError::new("error.debt_overpayment"));
    }
    let status = DebtStatus::for_balance(principal_minor, outstanding_minor);
    let changed = conn
        .execute(
            "UPDATE debts SET outstanding_minor = ?1, status = ?2 WHERE id = ?3",
            params![outstanding_minor, status.as_str(), debt_id],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.debt_missing"));
    }
    Ok(())
}

pub fn current_outstanding(conn: &Connection, debt_id: i64) -> AppResult<i64> {
    conn.query_row(
        "SELECT balance_after_minor FROM debt_ledger_entries
         WHERE debt_id = ?1 ORDER BY id DESC LIMIT 1",
        [debt_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(AppError::from)?
    .ok_or_else(|| AppError::new("error.debt_missing"))
}

fn map_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<DebtLedgerEntry> {
    let type_text = row.get::<_, String>(2)?;
    let Some(entry_type) = DebtEntryType::parse(&type_text) else {
        return invalid(2, "invalid debt entry type");
    };
    let method_text = row.get::<_, Option<String>>(5)?;
    let payment_method = match method_text.as_deref() {
        Some(value) => match PaymentMethod::parse(value) {
            Some(method) => Some(method),
            None => return invalid(5, "invalid debt payment method"),
        },
        None => None,
    };
    Ok(DebtLedgerEntry {
        id: row.get(0)?,
        debt_id: row.get(1)?,
        entry_type,
        amount_minor: row.get(3)?,
        balance_after_minor: row.get(4)?,
        payment_method,
        cash_received_minor: row.get(6)?,
        change_minor: row.get(7)?,
        return_id: row.get(8)?,
        actor_id: row.get(9)?,
        shift_id: row.get(10)?,
        created_at: row.get(11)?,
    })
}

const ENTRY_COLUMNS: &str = "id, debt_id, entry_type, amount_minor, balance_after_minor,
    payment_method, cash_received_minor, change_minor, return_id, actor_id, shift_id, created_at";

pub fn find_payment_by_operation(
    conn: &Connection,
    actor_id: i64,
    operation_id: &str,
) -> AppResult<Option<DebtLedgerEntry>> {
    let sql = format!(
        "SELECT {ENTRY_COLUMNS} FROM debt_ledger_entries
         WHERE actor_id = ?1 AND client_operation_id = ?2 AND entry_type = 'payment'"
    );
    conn.query_row(&sql, params![actor_id, operation_id], map_entry)
        .optional()
        .map_err(AppError::from)
}

pub fn ledger_entries_for_debt(conn: &Connection, debt_id: i64) -> AppResult<Vec<DebtLedgerEntry>> {
    let sql =
        format!("SELECT {ENTRY_COLUMNS} FROM debt_ledger_entries WHERE debt_id = ?1 ORDER BY id");
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map([debt_id], map_entry)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn detail(conn: &Connection, debt_id: i64) -> AppResult<Option<DebtDetail>> {
    let Some(debt) = find(conn, debt_id)? else {
        return Ok(None);
    };
    let ledger = ledger_entries_for_debt(conn, debt_id)?;
    Ok(Some(DebtDetail {
        debt,
        entries: ledger,
    }))
}

pub fn list(conn: &Connection, filter: &DebtFilter) -> AppResult<Vec<DebtSummary>> {
    let mut sql = format!("SELECT {DEBT_COLUMNS} FROM debts WHERE 1=1");
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(customer_id) = filter.customer_id {
        args.push(customer_id.into());
        sql.push_str(&format!(" AND customer_id = ?{}", args.len()));
    }
    if let Some(created_by) = filter.created_by {
        args.push(created_by.into());
        sql.push_str(&format!(" AND created_by = ?{}", args.len()));
    }
    if let Some(status) = filter.status {
        args.push(status.as_str().to_string().into());
        sql.push_str(&format!(" AND status = ?{}", args.len()));
    }
    if let Some(from) = filter.from {
        args.push(from.into());
        sql.push_str(&format!(" AND created_at >= ?{}", args.len()));
    }
    if let Some(to) = filter.to {
        args.push(to.into());
        sql.push_str(&format!(" AND created_at < ?{}", args.len()));
    }
    sql.push_str(" ORDER BY created_at DESC, id DESC");
    if filter.limit > 0 {
        args.push(filter.limit.clamp(1, 2000).into());
        sql.push_str(&format!(" LIMIT ?{}", args.len()));
    }
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), map_debt)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn total_outstanding(conn: &Connection, customer_id: Option<i64>) -> AppResult<i64> {
    let (sql, args) = match customer_id {
        Some(id) => (
            "SELECT outstanding_minor FROM debts WHERE customer_id = ?1",
            vec![id.into()],
        ),
        None => (
            "SELECT outstanding_minor FROM debts",
            Vec::<rusqlite::types::Value>::new(),
        ),
    };
    let mut stmt = conn.prepare(sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), |row| {
            row.get::<_, i64>(0)
        })
        .map_err(AppError::from)?;
    let mut total = 0i128;
    for value in rows {
        total = total
            .checked_add(value.map_err(AppError::from)? as i128)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    }
    i64::try_from(total).map_err(|_| AppError::new("error.numeric_overflow"))
}

pub fn collections_range(
    conn: &Connection,
    from: i64,
    to: i64,
    collector_id: Option<i64>,
) -> AppResult<(i64, i64)> {
    let (clause, args): (&str, Vec<rusqlite::types::Value>) = match collector_id {
        Some(id) => (
            " AND actor_id = ?3",
            vec![from.into(), to.into(), id.into()],
        ),
        None => ("", vec![from.into(), to.into()]),
    };
    let sql = format!(
        "SELECT amount_minor, payment_method FROM debt_ledger_entries
         WHERE entry_type = 'payment' AND created_at >= ?1 AND created_at < ?2{clause}"
    );
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(AppError::from)?;
    let mut cash = 0i128;
    let mut card = 0i128;
    for row in rows {
        let (amount, method) = row.map_err(AppError::from)?;
        match method.as_str() {
            "cash" => {
                cash = cash
                    .checked_add(amount as i128)
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
            }
            "card" => {
                card = card
                    .checked_add(amount as i128)
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
            }
            _ => return Err(AppError::new("error.database")),
        }
    }
    Ok((narrow(cash)?, narrow(card)?))
}

pub fn collections_for_shift(conn: &Connection, shift_id: i64) -> AppResult<(i64, i64)> {
    let mut stmt = conn
        .prepare(
            "SELECT amount_minor, payment_method FROM debt_ledger_entries
             WHERE entry_type = 'payment' AND shift_id = ?1",
        )
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([shift_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(AppError::from)?;
    let mut cash = 0i128;
    let mut card = 0i128;
    for row in rows {
        let (amount, method) = row.map_err(AppError::from)?;
        match method.as_str() {
            "cash" => {
                cash = cash
                    .checked_add(amount as i128)
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
            }
            "card" => {
                card = card
                    .checked_add(amount as i128)
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
            }
            _ => return Err(AppError::new("error.database")),
        }
    }
    Ok((narrow(cash)?, narrow(card)?))
}

fn narrow(value: i128) -> AppResult<i64> {
    i64::try_from(value).map_err(|_| AppError::new("error.numeric_overflow"))
}
