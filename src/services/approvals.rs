use rusqlite::Connection;

use crate::data::{audit, users};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::user::{Role, User};
use crate::services::password::PasswordHasher;

/// The throttle scope used for manager approvals for a specific admin username.
pub fn scope(username: &str) -> String {
    format!("override:{username}")
}

/// Verify active admin credentials without creating a shift and without
/// replacing the cashier's session. Audits success and failure.
pub fn verify_manager(
    conn: &Connection,
    hasher: &PasswordHasher,
    username: &str,
    password: &str,
    reason: &str,
    now: i64,
) -> AppResult<User> {
    let normalized = username.trim().to_ascii_lowercase();
    let scope = scope(&normalized);
    if users::is_locked(conn, &scope, now)? {
        let _ = audit::auth_event(
            conn,
            None,
            Some(&normalized),
            "approval_failed",
            Some(serde_json::json!({"reason": reason, "error": "locked"})),
            now,
        );
        return Err(AppError::new("auth.locked"));
    }
    let user = users::find_by_username(conn, &normalized)?;
    let valid = match user.as_ref() {
        Some(user) if user.is_active && user.role.is_admin() => {
            match users::password_hash(conn, user.id)? {
                Some(hash) => hasher.verify(password, &hash),
                None => false,
            }
        }
        _ => false,
    };
    if !valid {
        let locked_until = users::record_throttle_failure(conn, &scope, now, 5, 60)?;
        let _ = audit::auth_event(
            conn,
            user.as_ref().map(|u| u.id),
            Some(&normalized),
            "approval_failed",
            Some(serde_json::json!({"reason": reason, "locked": locked_until.is_some()})),
            now,
        );
        return Err(AppError::new("auth.invalid_credentials"));
    }
    let user = user.expect("valid user");
    if user.role != Role::Admin || !user.is_active {
        return Err(AppError::new("auth.admin_required"));
    }
    users::reset_throttle(conn, &scope)?;
    audit::auth_event(
        conn,
        Some(user.id),
        Some(&normalized),
        "approval_granted",
        Some(serde_json::json!({"reason": reason})),
        now,
    )?;
    Ok(user)
}

pub fn require_manager_override_enabled(enabled: bool) -> AppResult<()> {
    if enabled {
        Ok(())
    } else {
        Err(AppError::new("error.approval_disabled"))
    }
}
