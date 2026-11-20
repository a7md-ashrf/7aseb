use rusqlite::{params, Connection};

use crate::domain::errors::{AppError, AppResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterType {
    Sale,
    Return,
}

impl CounterType {
    fn as_str(self) -> &'static str {
        match self {
            CounterType::Sale => "sale",
            CounterType::Return => "return",
        }
    }
}

/// Allocate the next receipt/return number inside the caller's transaction.
pub fn next_number(
    conn: &Connection,
    business_date: &str,
    counter_type: CounterType,
    prefix: &str,
) -> AppResult<String> {
    let sequence: i64 = conn
        .query_row(
            "INSERT INTO receipt_counters(business_date, counter_type, next_sequence)
             VALUES (?1, ?2, 1)
             ON CONFLICT(business_date, counter_type)
             DO UPDATE SET next_sequence = next_sequence + 1
             RETURNING next_sequence",
            params![business_date, counter_type.as_str()],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    Ok(format!("{prefix}-{business_date}-{sequence:04}"))
}

pub fn current_sequence(
    conn: &Connection,
    business_date: &str,
    counter_type: CounterType,
) -> AppResult<i64> {
    let value: Option<i64> = conn
        .query_row(
            "SELECT next_sequence FROM receipt_counters WHERE business_date = ?1 AND counter_type = ?2",
            params![business_date, counter_type.as_str()],
            |row| row.get(0),
        )
        .optional()
        .map_err(AppError::from)?;
    Ok(value.unwrap_or(1))
}

use rusqlite::OptionalExtension;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences_increment_without_gaps() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE receipt_counters (
                business_date TEXT NOT NULL,
                counter_type TEXT NOT NULL,
                next_sequence INTEGER NOT NULL DEFAULT 1,
                PRIMARY KEY (business_date, counter_type)
            );",
        )
        .unwrap();
        assert_eq!(
            next_number(&conn, "20260101", CounterType::Sale, "INV").unwrap(),
            "INV-20260101-0001"
        );
        assert_eq!(
            next_number(&conn, "20260101", CounterType::Sale, "INV").unwrap(),
            "INV-20260101-0002"
        );
        assert_eq!(
            next_number(&conn, "20260101", CounterType::Return, "RET").unwrap(),
            "RET-20260101-0001"
        );
    }
}
