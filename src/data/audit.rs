use rusqlite::{params, Connection};

use crate::domain::errors::{AppError, AppResult};

#[derive(Debug, Clone, PartialEq)]
pub struct AuditEvent {
    pub id: i64,
    pub actor_id: Option<i64>,
    pub actor_name: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub details_json: Option<String>,
    pub shift_id: Option<i64>,
    pub created_at: i64,
}

#[allow(clippy::too_many_arguments)]
pub fn log(
    conn: &Connection,
    actor_id: Option<i64>,
    action: &str,
    entity_type: &str,
    entity_id: Option<&str>,
    details: Option<serde_json::Value>,
    shift_id: Option<i64>,
    now: i64,
) -> AppResult<()> {
    let details_json =
        details.map(|value| serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string()));
    conn.execute(
        "INSERT INTO audit_events(
            actor_id, action, entity_type, entity_id, details_json, shift_id, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            actor_id,
            action,
            entity_type,
            entity_id,
            details_json,
            shift_id,
            now
        ],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn auth_event(
    conn: &Connection,
    user_id: Option<i64>,
    username_attempted: Option<&str>,
    event_type: &str,
    details: Option<serde_json::Value>,
    now: i64,
) -> AppResult<()> {
    let details_json =
        details.map(|value| serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string()));
    conn.execute(
        "INSERT INTO auth_events(user_id, username_attempted, event_type, occurred_at, details_json)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![user_id, username_attempted, event_type, now, details_json],
    )
    .map_err(AppError::from)?;
    Ok(())
}

const COLUMNS: &str = "a.id, a.actor_id, u.display_name, a.action, a.entity_type, a.entity_id,
    a.details_json, a.shift_id, a.created_at";

fn map_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuditEvent> {
    Ok(AuditEvent {
        id: row.get(0)?,
        actor_id: row.get(1)?,
        actor_name: row.get(2)?,
        action: row.get(3)?,
        entity_type: row.get(4)?,
        entity_id: row.get(5)?,
        details_json: row.get(6)?,
        shift_id: row.get(7)?,
        created_at: row.get(8)?,
    })
}

pub struct AuditFilter {
    pub actor_id: Option<i64>,
    pub action: Option<String>,
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub limit: i64,
}

pub fn list(conn: &Connection, filter: &AuditFilter) -> AppResult<Vec<AuditEvent>> {
    let mut sql = format!(
        "SELECT {COLUMNS} FROM audit_events a LEFT JOIN users u ON u.id = a.actor_id WHERE 1=1"
    );
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(actor_id) = filter.actor_id {
        args.push(actor_id.into());
        sql.push_str(&format!(" AND a.actor_id = ?{}", args.len()));
    }
    if let Some(action) = filter.action.as_ref().filter(|a| !a.trim().is_empty()) {
        args.push(format!("%{}%", action.trim()).into());
        sql.push_str(&format!(" AND a.action LIKE ?{}", args.len()));
    }
    if let Some(from) = filter.from {
        args.push(from.into());
        sql.push_str(&format!(" AND a.created_at >= ?{}", args.len()));
    }
    if let Some(to) = filter.to {
        args.push(to.into());
        sql.push_str(&format!(" AND a.created_at < ?{}", args.len()));
    }
    args.push(filter.limit.clamp(1, 5000).into());
    sql.push_str(&format!(
        " ORDER BY a.created_at DESC, a.id DESC LIMIT ?{}",
        args.len()
    ));

    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), map_event)
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub type AuthEventRow = (i64, Option<i64>, Option<String>, String, i64);

/// Filters for the `/audit` auth-events view (AUD-11).
#[derive(Default, Clone)]
pub struct AuthEventFilter {
    pub actor_id: Option<i64>,
    pub action: Option<String>,
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub limit: i64,
}

pub fn list_auth_events(
    conn: &Connection,
    filter: &AuthEventFilter,
) -> AppResult<Vec<AuthEventRow>> {
    // AUD-11: honor filters, `LEFT JOIN users` + `username_attempted` fallback
    // (so `lock`/`reauth_failed` aren't blank), `, id DESC`.
    let mut sql = String::from(
        "SELECT a.id, a.user_id, COALESCE(u.display_name, a.username_attempted),
                a.event_type, a.occurred_at
         FROM auth_events a LEFT JOIN users u ON u.id = a.user_id
         WHERE 1=1",
    );
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(actor_id) = filter.actor_id {
        args.push(actor_id.into());
        sql.push_str(&format!(" AND a.user_id = ?{}", args.len()));
    }
    if let Some(action) = filter.action.as_ref().filter(|a| !a.trim().is_empty()) {
        args.push(format!("%{}%", action.trim()).into());
        sql.push_str(&format!(" AND a.event_type LIKE ?{}", args.len()));
    }
    if let Some(from) = filter.from {
        args.push(from.into());
        sql.push_str(&format!(" AND a.occurred_at >= ?{}", args.len()));
    }
    if let Some(to) = filter.to {
        args.push(to.into());
        sql.push_str(&format!(" AND a.occurred_at < ?{}", args.len()));
    }
    args.push(filter.limit.clamp(1, 2000).into());
    sql.push_str(&format!(
        " ORDER BY a.occurred_at DESC, a.id DESC LIMIT ?{}",
        args.len()
    ));
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}
