use rusqlite::{params, Connection, OptionalExtension};

use crate::domain::errors::{AppError, AppResult};
use crate::domain::user::{Actor, Role, User};

const USER_COLUMNS: &str = "id, username, display_name, role, is_active, must_change_password, \
     created_at, last_login_at";

fn map_user(row: &rusqlite::Row<'_>) -> rusqlite::Result<User> {
    let role_text = row.get::<_, String>(3)?;
    let role = Role::parse(&role_text).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            3,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("invalid user role: {role_text}"),
            )),
        )
    })?;
    Ok(User {
        id: row.get(0)?,
        username: row.get(1)?,
        display_name: row.get(2)?,
        role,
        is_active: row.get::<_, i64>(4)? == 1,
        must_change_password: row.get::<_, i64>(5)? == 1,
        created_at: row.get(6)?,
        last_login_at: row.get(7)?,
    })
}

pub fn find_by_id(conn: &Connection, id: i64) -> AppResult<Option<User>> {
    let sql = format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?1");
    conn.query_row(&sql, [id], map_user)
        .optional()
        .map_err(AppError::from)
}

pub fn find_by_username(conn: &Connection, username: &str) -> AppResult<Option<User>> {
    let sql = format!("SELECT {USER_COLUMNS} FROM users WHERE username = ?1");
    conn.query_row(&sql, [username], map_user)
        .optional()
        .map_err(AppError::from)
}

pub fn list(conn: &Connection) -> AppResult<Vec<User>> {
    let sql = format!("SELECT {USER_COLUMNS} FROM users ORDER BY username");
    let mut stmt = conn.prepare(&sql).map_err(AppError::from)?;
    let rows = stmt.query_map([], map_user).map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn count_users(conn: &Connection) -> AppResult<i64> {
    conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
        .map_err(AppError::from)
}

/// Verify an in-memory `Actor` against the database: the user must exist
/// and be active. Rejects stale actors whose user was deactivated after the
/// session started.
pub fn verify_actor(conn: &Connection, actor: &Actor) -> AppResult<User> {
    let user =
        find_by_id(conn, actor.user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
    if !user.is_active {
        return Err(AppError::new("auth.inactive"));
    }
    Ok(user)
}

pub fn list_active_names(conn: &Connection) -> AppResult<Vec<(i64, String)>> {
    let mut stmt = conn
        .prepare("SELECT id, display_name FROM users WHERE is_active = 1 ORDER BY display_name")
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(AppError::from)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

pub fn count_active_admins(conn: &Connection) -> AppResult<i64> {
    conn.query_row(
        "SELECT COUNT(*) FROM users WHERE is_active = 1 AND role = 'admin'",
        [],
        |row| row.get(0),
    )
    .map_err(AppError::from)
}

pub struct NewUser<'a> {
    pub username: &'a str,
    pub display_name: &'a str,
    pub role: Role,
    pub password_hash: &'a str,
    pub must_change_password: bool,
    pub created_by: Option<i64>,
}

pub fn insert(conn: &Connection, user: NewUser<'_>, now: i64) -> AppResult<i64> {
    conn.execute(
        "INSERT INTO users(
            username, display_name, password_hash, role, is_active, must_change_password,
            created_at, updated_at, password_changed_at, created_by
         ) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?6, ?6, ?7)",
        params![
            user.username,
            user.display_name,
            user.password_hash,
            user.role.as_str(),
            if user.must_change_password { 1 } else { 0 },
            now,
            user.created_by,
        ],
    )
    .map_err(AppError::from)?;
    Ok(conn.last_insert_rowid())
}

pub fn password_hash(conn: &Connection, id: i64) -> AppResult<Option<String>> {
    conn.query_row(
        "SELECT password_hash FROM users WHERE id = ?1",
        [id],
        |row| row.get(0),
    )
    .optional()
    .map_err(AppError::from)
}

pub fn update_password(
    conn: &Connection,
    id: i64,
    hash: &str,
    must_change: bool,
    now: i64,
) -> AppResult<()> {
    let username: Option<String> = conn
        .query_row("SELECT username FROM users WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(AppError::from)?;
    conn.execute(
        "UPDATE users SET password_hash = ?1, must_change_password = ?2,
         password_changed_at = ?3, updated_at = ?3
         WHERE id = ?4",
        params![hash, if must_change { 1 } else { 0 }, now, id],
    )
    .map_err(AppError::from)?;
    // `login_throttle` is the single source of truth for lockouts: a password
    // change must clear every scope for that user.
    if let Some(username) = username {
        reset_all_throttles(conn, id, &username)?;
    }
    Ok(())
}

pub fn update_username(conn: &Connection, id: i64, username: &str, now: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE users SET username = ?1, updated_at = ?2 WHERE id = ?3",
        params![username, now, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn update_display_name(
    conn: &Connection,
    id: i64,
    display_name: &str,
    now: i64,
) -> AppResult<()> {
    conn.execute(
        "UPDATE users SET display_name = ?1, updated_at = ?2 WHERE id = ?3",
        params![display_name, now, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn set_active(conn: &Connection, id: i64, active: bool, now: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE users SET is_active = ?1, updated_at = ?2 WHERE id = ?3",
        params![if active { 1 } else { 0 }, now, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn update_role(conn: &Connection, id: i64, role: Role, now: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE users SET role = ?1, updated_at = ?2 WHERE id = ?3",
        params![role.as_str(), now, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn record_login(conn: &Connection, id: i64, now: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE users SET last_login_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )
    .map_err(AppError::from)?;
    Ok(())
}

/// Clear every brute-force throttle scope belonging to a user (or username).
/// Called after password/username changes and successful login.
pub fn reset_all_throttles(conn: &Connection, user_id: i64, username: &str) -> AppResult<()> {
    for scope in [
        format!("login:{username}"),
        format!("reauth:{user_id}"),
        format!("unlock:{username}"),
        format!("recovery:{username}"),
        format!("override:{username}"),
    ] {
        reset_throttle(conn, &scope)?;
    }
    Ok(())
}

pub fn replace_recovery_code(
    conn: &Connection,
    user_id: i64,
    code_hash: &str,
    now: i64,
) -> AppResult<()> {
    conn.execute(
        "DELETE FROM admin_recovery_codes WHERE user_id = ?1 AND used_at IS NULL",
        [user_id],
    )
    .map_err(AppError::from)?;
    conn.execute(
        "INSERT INTO admin_recovery_codes(user_id, code_hash, created_at) VALUES (?1, ?2, ?3)",
        params![user_id, code_hash, now],
    )
    .map_err(AppError::from)?;
    Ok(())
}

pub fn active_recovery_code(conn: &Connection, user_id: i64) -> AppResult<Option<(i64, String)>> {
    conn.query_row(
        "SELECT id, code_hash FROM admin_recovery_codes
         WHERE user_id = ?1 AND used_at IS NULL ORDER BY id DESC LIMIT 1",
        [user_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(AppError::from)
}

pub fn consume_recovery_code(conn: &Connection, code_id: i64, now: i64) -> AppResult<bool> {
    let changed = conn
        .execute(
            "UPDATE admin_recovery_codes SET used_at = ?1 WHERE id = ?2 AND used_at IS NULL",
            params![now, code_id],
        )
        .map_err(AppError::from)?;
    Ok(changed == 1)
}

// ---------------------------------------------------------------------------
// Login throttling
// ---------------------------------------------------------------------------

pub struct Throttle {
    pub failed_count: i64,
    pub locked_until: Option<i64>,
    pub last_attempt_at: i64,
}

/// Failed attempts older than this (while not locked) decay to zero (AUD-09).
pub const THROTTLE_DECAY_MS: i64 = 15 * 60 * 1000;

pub fn throttle(conn: &Connection, scope: &str) -> AppResult<Option<Throttle>> {
    conn.query_row(
        "SELECT failed_count, locked_until, last_attempt_at FROM login_throttle WHERE username = ?1",
        [scope],
        |row| {
            Ok(Throttle {
                failed_count: row.get(0)?,
                locked_until: row.get(1)?,
                last_attempt_at: row.get(2)?,
            })
        },
    )
    .optional()
    .map_err(AppError::from)
}

/// Returns true when the scope is currently locked.
pub fn is_locked(conn: &Connection, scope: &str, now: i64) -> AppResult<bool> {
    let Some(state) = throttle(conn, scope)? else {
        return Ok(false);
    };
    if let Some(until) = state.locked_until {
        if until > now {
            return Ok(true);
        }
        // Lockout expired: reset the consecutive counter.
        reset_throttle(conn, scope)?;
    } else if state.failed_count > 0
        && now.saturating_sub(state.last_attempt_at) > THROTTLE_DECAY_MS
    {
        // AUD-09: stale partial failures decay; `last_attempt_at` is read.
        reset_throttle(conn, scope)?;
    }
    Ok(false)
}

/// Record a failure and return the lockout timestamp when the threshold is reached.
pub fn record_throttle_failure(
    conn: &Connection,
    scope: &str,
    now: i64,
    max_failures: i64,
    lock_seconds: i64,
) -> AppResult<Option<i64>> {
    let existing = throttle(conn, scope)?;
    // AUD-09: a stale partial count (not locked, older than the decay window)
    // restarts from zero.
    let prior = match existing {
        Some(t)
            if t.locked_until.is_none()
                && now.saturating_sub(t.last_attempt_at) > THROTTLE_DECAY_MS =>
        {
            0
        }
        Some(t) => t.failed_count,
        None => 0,
    };
    let failed = prior + 1;
    let locked_until = if failed >= max_failures {
        Some(now + lock_seconds * 1000)
    } else {
        None
    };
    conn.execute(
        "INSERT INTO login_throttle(username, failed_count, locked_until, last_attempt_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(username) DO UPDATE SET
             failed_count = excluded.failed_count,
             locked_until = excluded.locked_until,
             last_attempt_at = excluded.last_attempt_at",
        params![scope, failed, locked_until, now],
    )
    .map_err(AppError::from)?;
    Ok(locked_until)
}

pub fn reset_throttle(conn: &Connection, scope: &str) -> AppResult<()> {
    conn.execute("DELETE FROM login_throttle WHERE username = ?1", [scope])
        .map_err(AppError::from)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::db::Db;

    // AUD-09: stale partial failures decay; `last_attempt_at` is read.
    #[test]
    fn throttle_failed_count_decays_after_window() {
        let db = Db::open_in_memory().unwrap();
        let conn = db.lock().unwrap();
        let now = 1_000_000_000_000i64;
        // 4 failures recorded "long ago"
        for _ in 0..4 {
            record_throttle_failure(&conn, "login:u", now, 5, 300).unwrap();
        }
        let t = throttle(&conn, "login:u").unwrap().unwrap();
        assert_eq!(t.failed_count, 4);
        assert!(t.last_attempt_at > 0);
        // still locked? no (4 < 5). But a 5th failure right after locks.
        let locked = record_throttle_failure(&conn, "login:u", now + 1_000, 5, 300).unwrap();
        assert!(locked.is_some());
        reset_throttle(&conn, "login:u").unwrap();

        // 4 failures long ago, then a fresh failure after decay window -> count=1
        for _ in 0..4 {
            record_throttle_failure(&conn, "login:u", now, 5, 300).unwrap();
        }
        let after =
            record_throttle_failure(&conn, "login:u", now + THROTTLE_DECAY_MS + 1, 5, 300).unwrap();
        assert!(after.is_none(), "stale count decayed, not locked");
        assert_eq!(throttle(&conn, "login:u").unwrap().unwrap().failed_count, 1);
    }
}
