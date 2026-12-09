use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::shift::{Shift, ShiftSummary};

const SHIFT_COLUMNS: &str = "s.id, s.user_id, u.display_name, u.username, s.started_at, s.ended_at,
    s.is_open, s.opening_float_minor, s.counted_cash_minor, s.expected_cash_minor,
    s.variance_minor, s.close_note, s.end_reason, s.ended_by_user_id, s.last_activity_at";

fn map_shift(row: &rusqlite::Row<'_>) -> rusqlite::Result<Shift> {
    Ok(Shift {
        id: row.get(0)?,
        user_id: row.get(1)?,
        user_name: row.get(2)?,
        username: row.get(3)?,
        started_at: row.get(4)?,
        ended_at: row.get(5)?,
        is_open: row.get::<_, i64>(6)? == 1,
        opening_float_minor: row.get(7)?,
        counted_cash_minor: row.get(8)?,
        expected_cash_minor: row.get(9)?,
        variance_minor: row.get(10)?,
        close_note: row.get(11)?,
        end_reason: row.get(12)?,
        ended_by_user_id: row.get(13)?,
        last_activity_at: row.get(14)?,
    })
}

pub fn current_open(conn: &Connection) -> AppResult<Option<Shift>> {
    let sql = format!(
        "SELECT {SHIFT_COLUMNS} FROM shifts s JOIN users u ON u.id = s.user_id
         WHERE s.is_open = 1 LIMIT 1"
    );
    conn.query_row(&sql, [], map_shift)
        .optional()
        .map_err(AppError::from)
}

pub fn find(conn: &Connection, id: i64) -> AppResult<Option<Shift>> {
    let sql = format!(
        "SELECT {SHIFT_COLUMNS} FROM shifts s JOIN users u ON u.id = s.user_id WHERE s.id = ?1"
    );
    conn.query_row(&sql, [id], map_shift)
        .optional()
        .map_err(AppError::from)
}

pub fn open(conn: &Connection, user_id: i64, opening_float_minor: i64, now: i64) -> AppResult<i64> {
    if current_open(conn)?.is_some() {
        return Err(AppError::new("auth.active_shift"));
    }
    conn.execute(
        "INSERT INTO shifts(user_id, started_at, is_open, opening_float_minor, last_activity_at)
         VALUES (?1, ?2, 1, ?3, ?2)",
        params![user_id, now, opening_float_minor.max(0)],
    )
    .map_err(AppError::from)?;
    crate::data::db::touch_last_seen(conn, now)?;
    Ok(conn.last_insert_rowid())
}

pub fn touch(conn: &Connection, shift_id: i64, now: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE shifts SET last_activity_at = ?1 WHERE id = ?2 AND is_open = 1",
        params![now, shift_id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn compute_expected_cash(conn: &Connection, shift_id: i64) -> AppResult<i64> {
    let opening: i64 = conn
        .query_row(
            "SELECT opening_float_minor FROM shifts WHERE id = ?1",
            [shift_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    let cash_sales: i64 = conn
        .query_row(
            "SELECT COALESCE(CAST(SUM(total_minor) AS INTEGER), 0) FROM sales
             WHERE shift_id = ?1 AND payment_method = 'cash'",
            [shift_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    let cash_refunds: i64 = conn
        .query_row(
            "SELECT COALESCE(CAST(SUM(rs.amount_minor) AS INTEGER), 0)
             FROM return_settlements rs JOIN returns r ON r.id = rs.return_id
             WHERE r.shift_id = ?1 AND rs.kind = 'cash'",
            [shift_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    let (cash_collections, _) = crate::data::debts::collections_for_shift(conn, shift_id)?;
    opening
        .checked_add(cash_sales)
        .and_then(|value| value.checked_add(cash_collections))
        .and_then(|value| value.checked_sub(cash_refunds))
        .ok_or_else(|| AppError::new("error.numeric_overflow"))
}

#[allow(clippy::too_many_arguments)]
pub fn close(
    conn: &Connection,
    shift_id: i64,
    counted_cash_minor: Option<i64>,
    expected_cash_minor: i64,
    variance_minor: Option<i64>,
    close_note: Option<&str>,
    end_reason: &str,
    ended_by_user_id: Option<i64>,
    now: i64,
) -> AppResult<()> {
    let changed = conn
        .execute(
            "UPDATE shifts SET is_open = 0, ended_at = ?1, counted_cash_minor = ?2,
             expected_cash_minor = ?3, variance_minor = ?4, close_note = ?5,
             end_reason = ?6, ended_by_user_id = ?7
             WHERE id = ?8 AND is_open = 1",
            params![
                now,
                counted_cash_minor,
                expected_cash_minor,
                variance_minor,
                close_note,
                end_reason,
                ended_by_user_id,
                shift_id
            ],
        )
        .map_err(AppError::from)?;
    if changed != 1 {
        return Err(AppError::new("error.shift_not_open"));
    }
    crate::data::db::touch_last_seen(conn, now)?;
    Ok(())
}

/// Close every shift left open by a crash or forced quit.
pub fn close_stale(conn: &Connection, now: i64) -> AppResult<Vec<Shift>> {
    let mut stmt = conn
        .prepare("SELECT id FROM shifts WHERE is_open = 1")
        .map_err(AppError::from)?;
    let ids = stmt
        .query_map([], |row| row.get::<_, i64>(0))
        .map_err(AppError::from)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from)?;
    let mut closed = Vec::new();
    for id in ids {
        let expected = compute_expected_cash(conn, id)?;
        let shift = find(conn, id)?;
        // §2.1: end a stale shift at its last activity, not "now".
        let ended_at = match shift.as_ref() {
            Some(s) => match s.last_activity_at {
                Some(t) if t >= s.started_at => t,
                _ => now,
            },
            None => now,
        };
        close(
            conn,
            id,
            None,
            expected,
            None,
            Some("أُغلقت تلقائياً عند إعادة تشغيل التطبيق"),
            crate::domain::shift::END_REASON_APP_RESTARTED,
            shift.as_ref().map(|s| s.user_id),
            ended_at,
        )?;
        if let Some(shift) = find(conn, id)? {
            // AUD-12: audit row written inside the close_stale transaction.
            crate::data::audit::log(
                conn,
                Some(shift.user_id),
                "shift_auto_closed",
                "shift",
                Some(&shift.id.to_string()),
                Some(serde_json::json!({"reason": "app_restarted"})),
                Some(shift.id),
                now,
            )?;
            closed.push(shift);
        }
    }
    Ok(closed)
}

pub fn list_all(conn: &Connection, from: i64, to: i64, limit: i64) -> AppResult<Vec<Shift>> {
    let mut sql = format!(
        "SELECT {SHIFT_COLUMNS} FROM shifts s JOIN users u ON u.id = s.user_id
         WHERE s.started_at >= ?1 AND s.started_at < ?2
         ORDER BY s.started_at DESC"
    );
    if limit > 0 {
        sql.push_str(" LIMIT ?3");
    }
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = if limit > 0 {
        stmt.query_map(params![from, to, limit.clamp(1, 5000)], map_shift)
    } else {
        stmt.query_map(params![from, to], map_shift)
    }
    .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn list_for_user(
    conn: &Connection,
    user_id: i64,
    from: i64,
    to: i64,
    limit: i64,
) -> AppResult<Vec<Shift>> {
    let mut sql = format!(
        "SELECT {SHIFT_COLUMNS} FROM shifts s JOIN users u ON u.id = s.user_id
         WHERE s.user_id = ?1 AND s.started_at >= ?2 AND s.started_at < ?3
         ORDER BY s.started_at DESC"
    );
    if limit > 0 {
        sql.push_str(" LIMIT ?4");
    }
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = if limit > 0 {
        stmt.query_map(params![user_id, from, to, limit.clamp(1, 5000)], map_shift)
    } else {
        stmt.query_map(params![user_id, from, to], map_shift)
    }
    .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn summary(conn: &Connection, shift: Shift) -> AppResult<ShiftSummary> {
    let (sales_count, gross, cash_sales, card_sales, credit_sales): (i64, i64, i64, i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(CAST(SUM(total_minor) AS INTEGER), 0),
                    COALESCE(CAST(SUM(CASE WHEN payment_method='cash' THEN total_minor ELSE 0 END) AS INTEGER), 0),
                    COALESCE(CAST(SUM(CASE WHEN payment_method='card' THEN total_minor ELSE 0 END) AS INTEGER), 0),
                    COALESCE(CAST(SUM(CASE WHEN payment_method='credit' THEN total_minor ELSE 0 END) AS INTEGER), 0)
             FROM sales WHERE shift_id = ?1",
            [shift.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .map_err(AppError::from)?;
    let (refunds_count, refunds_total): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(CAST(SUM(total_minor) AS INTEGER), 0)
             FROM returns WHERE shift_id = ?1",
            [shift.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(AppError::from)?;
    let cash_refunds: i64 = conn
        .query_row(
            "SELECT COALESCE(CAST(SUM(rs.amount_minor) AS INTEGER), 0)
             FROM return_settlements rs JOIN returns r ON r.id = rs.return_id
             WHERE r.shift_id = ?1 AND rs.kind = 'cash'",
            [shift.id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    let debt_return_reductions: i64 = conn
        .query_row(
            "SELECT COALESCE(CAST(SUM(rs.amount_minor) AS INTEGER), 0)
             FROM return_settlements rs JOIN returns r ON r.id = rs.return_id
             WHERE r.shift_id = ?1 AND rs.kind = 'debt_reduction'",
            [shift.id],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    let (debt_cash_collections, debt_card_collections) =
        crate::data::debts::collections_for_shift(conn, shift.id)?;
    let recomputed_expected = shift
        .opening_float_minor
        .checked_add(cash_sales)
        .and_then(|value| value.checked_add(debt_cash_collections))
        .and_then(|value| value.checked_sub(cash_refunds))
        .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    // Closed shifts keep the values recorded at close time. Recomputing them
    // could silently change history if later returns reference this shift in a
    // restored/edited database.
    let expected = if !shift.is_open {
        shift.expected_cash_minor.unwrap_or(recomputed_expected)
    } else {
        recomputed_expected
    };
    let counted_cash_minor = shift.counted_cash_minor;
    let variance = if !shift.is_open && shift.variance_minor.is_some() {
        shift.variance_minor
    } else {
        counted_cash_minor
            .map(|counted| {
                counted
                    .checked_sub(expected)
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))
            })
            .transpose()?
    };
    Ok(ShiftSummary {
        shift,
        sales_count,
        sales_gross_minor: gross,
        cash_sales_minor: cash_sales,
        card_sales_minor: card_sales,
        credit_sales_minor: credit_sales,
        debt_cash_collections_minor: debt_cash_collections,
        debt_card_collections_minor: debt_card_collections,
        debt_return_reductions_minor: debt_return_reductions,
        refunds_count,
        refunds_total_minor: refunds_total,
        cash_refunds_minor: cash_refunds,
        expected_cash_minor: expected,
        counted_cash_minor,
        variance_minor: variance,
    })
}
