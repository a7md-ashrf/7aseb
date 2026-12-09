use crate::data::{audit, db::Db, shifts, users};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::shift::{Shift, END_REASON_FORCED, END_REASON_PASSWORD_RESET};
use crate::domain::user::{
    validate_display_name, validate_password, validate_username, Role, Session, User,
};
use crate::platform::clock::now_ms;
use crate::services::password::{normalize_recovery_code, recovery_code, PasswordHasher};
use crate::services::users::replace_user_password;
use rusqlite::Connection;

#[derive(Debug, Clone, PartialEq)]
pub struct SetupResult {
    pub user: User,
    pub recovery_code: Option<String>,
}

pub fn setup_first_user(
    db: &Db,
    hasher: &PasswordHasher,
    username: &str,
    display_name: &str,
    password: &str,
    confirm: &str,
    with_recovery: bool,
) -> AppResult<SetupResult> {
    let username = validate_username(username)?;
    let display_name = validate_display_name(display_name)?;
    validate_password(password)?;
    if password != confirm {
        return Err(AppError::new("error.password_mismatch"));
    }
    let hash = hasher.hash(password)?;
    let raw_code = if with_recovery {
        Some(recovery_code())
    } else {
        None
    };
    let code_hash = match &raw_code {
        Some(code) => Some(hasher.hash(&normalize_recovery_code(code))?),
        None => None,
    };
    let now = now_ms();

    let user_id = db.txn(|tx| {
        if users::count_users(tx)? > 0 {
            return Err(AppError::new("error.setup_completed"));
        }
        let id = users::insert(
            tx,
            users::NewUser {
                username: &username,
                display_name: &display_name,
                role: Role::Admin,
                password_hash: &hash,
                must_change_password: false,
                created_by: None,
            },
            now,
        )?;
        if let Some(code_hash) = &code_hash {
            users::replace_recovery_code(tx, id, code_hash, now)?;
        }
        audit::auth_event(tx, Some(id), Some(&username), "setup_completed", None, now)?;
        audit::log(
            tx,
            Some(id),
            "setup_completed",
            "user",
            Some(&id.to_string()),
            Some(serde_json::json!({"username": username})),
            None,
            now,
        )?;
        if code_hash.is_some() {
            audit::auth_event(
                tx,
                Some(id),
                Some(&username),
                "recovery_code_generated",
                None,
                now,
            )?;
        }
        Ok(id)
    })?;

    let user = {
        let conn = db.lock()?;
        users::find_by_id(&conn, user_id)?
    }
    .ok_or_else(|| AppError::new("error.user_missing"))?;
    Ok(SetupResult {
        user,
        recovery_code: raw_code,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum LoginOutcome {
    LoggedIn(Session),
    MustChangePassword(User),
    ActiveShift(Shift),
}

pub fn login(
    db: &Db,
    hasher: &PasswordHasher,
    username_input: &str,
    password: &str,
    opening_float_minor: i64,
) -> AppResult<LoginOutcome> {
    let username = username_input.trim().to_ascii_lowercase();
    let now = now_ms();

    let (user, hash) = {
        let conn = db.lock()?;
        if users::is_locked(&conn, &format!("login:{username}"), now)? {
            return Err(AppError::new("auth.locked"));
        }
        let user = users::find_by_username(&conn, &username)?;
        let hash = match &user {
            Some(user) => users::password_hash(&conn, user.id)?,
            None => None,
        };
        (user, hash)
    };

    let valid = hash
        .as_deref()
        .map(|hash| hasher.verify(password, hash))
        .unwrap_or(false);

    if !valid {
        let conn = db.lock()?;
        let scope = format!("login:{username}");
        let locked_until = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
        audit::auth_event(
            &conn,
            user.as_ref().map(|u| u.id),
            Some(&username),
            "login_failed",
            Some(serde_json::json!({"locked": locked_until.is_some()})),
            now,
        )?;
        return Err(AppError::new("auth.invalid_credentials"));
    }

    let user = user.ok_or_else(|| AppError::new("auth.invalid_credentials"))?;
    if !user.is_active {
        let conn = db.lock()?;
        audit::auth_event(
            &conn,
            Some(user.id),
            Some(&username),
            "login_failed",
            Some(serde_json::json!({"reason": "inactive"})),
            now,
        )?;
        return Err(AppError::new("auth.inactive"));
    }

    if user.must_change_password {
        let conn = db.lock()?;
        users::reset_all_throttles(&conn, user.id, &username)?;
        users::record_login(&conn, user.id, now)?;
        audit::auth_event(
            &conn,
            Some(user.id),
            Some(&username),
            "login_success",
            Some(serde_json::json!({"must_change_password": true})),
            now,
        )?;
        return Ok(LoginOutcome::MustChangePassword(user));
    }

    let conn = db.lock()?;
    users::reset_all_throttles(&conn, user.id, &username)?;
    if let Some(shift) = shifts::current_open(&conn)? {
        audit::auth_event(
            &conn,
            Some(user.id),
            Some(&username),
            "login_success",
            Some(serde_json::json!({"blocked_by_active_shift": shift.id})),
            now,
        )?;
        return Ok(LoginOutcome::ActiveShift(shift));
    }
    drop(conn);

    let session = db.txn(|tx| {
        let refreshed =
            users::find_by_id(tx, user.id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        if !refreshed.is_active {
            return Err(AppError::new("auth.inactive"));
        }
        if refreshed.must_change_password {
            return Err(AppError::new("must_change_password"));
        }
        if shifts::current_open(tx)?.is_some() {
            return Err(AppError::new("auth.active_shift"));
        }
        let shift_id = shifts::open(tx, user.id, opening_float_minor, now)?;
        users::record_login(tx, user.id, now)?;
        audit::auth_event(
            tx,
            Some(user.id),
            Some(&username),
            "login_success",
            Some(serde_json::json!({"shift_id": shift_id})),
            now,
        )?;
        let shift = shifts::find(tx, shift_id)?;
        Ok(Session {
            user: refreshed,
            shift,
        })
    })?;

    Ok(LoginOutcome::LoggedIn(session))
}

pub fn require_current_password(
    db: &Db,
    hasher: &PasswordHasher,
    user_id: i64,
    password: &str,
) -> AppResult<()> {
    let now = now_ms();
    let scope = format!("reauth:{user_id}");
    let conn = db.lock()?;
    let current =
        users::find_by_id(&conn, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
    if !current.is_active {
        return Err(AppError::new("auth.inactive"));
    }
    if users::is_locked(&conn, &scope, now)? {
        return Err(AppError::new("auth.locked"));
    }
    let ok = match users::password_hash(&conn, user_id)? {
        Some(hash) => hasher.verify(password, &hash),
        None => false,
    };
    if ok {
        users::reset_throttle(&conn, &scope)?;
        return Ok(());
    }
    let locked_until = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
    audit::auth_event(
        &conn,
        Some(user_id),
        None,
        "reauth_failed",
        Some(serde_json::json!({"locked": locked_until.is_some()})),
        now,
    )?;
    Err(AppError::new("auth.wrong_password"))
}

/// Complete a forced password change after an admin reset.
pub fn complete_forced_change(
    db: &Db,
    hasher: &PasswordHasher,
    user_id: i64,
    new_password: &str,
    confirm: &str,
    username: &str,
) -> AppResult<User> {
    validate_password(new_password)?;
    if new_password != confirm {
        return Err(AppError::new("error.password_mismatch"));
    }
    let hash = hasher.hash(new_password)?;
    let now = now_ms();
    db.txn(|tx| {
        let user =
            users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        if !user.is_active {
            return Err(AppError::new("auth.inactive"));
        }
        if !user.must_change_password {
            return Err(AppError::new("error.password_change_not_required"));
        }
        let current_hash = users::password_hash(tx, user_id)?
            .ok_or_else(|| AppError::new("error.user_missing"))?;
        if hasher.verify(new_password, &current_hash) {
            return Err(AppError::new("error.password_same_as_old"));
        }
        users::update_password(tx, user_id, &hash, false, now)?;
        audit::auth_event(
            tx,
            Some(user_id),
            Some(username),
            "password_changed",
            Some(serde_json::json!({"forced": true})),
            now,
        )?;
        audit::log(
            tx,
            Some(user_id),
            "password_changed",
            "user",
            Some(&user_id.to_string()),
            Some(serde_json::json!({"forced": true})),
            None,
            now,
        )?;
        Ok(users::find_by_id(tx, user_id)?.expect("user exists"))
    })
}

#[derive(Debug, Clone, Default)]
pub struct CredentialChange {
    pub current_password: String,
    pub new_username: Option<String>,
    pub new_display_name: Option<String>,
    pub new_password: Option<String>,
    pub confirm_password: Option<String>,
}

pub fn change_credentials(
    db: &Db,
    hasher: &PasswordHasher,
    user_id: i64,
    change: CredentialChange,
) -> AppResult<User> {
    require_current_password(db, hasher, user_id, &change.current_password)?;

    let new_username = match change.new_username.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => Some(validate_username(value)?),
        _ => None,
    };
    let new_display_name = match change.new_display_name.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => Some(validate_display_name(value)?),
        _ => None,
    };
    let new_hash = match change.new_password.as_deref() {
        Some(password) if !password.is_empty() => {
            validate_password(password)?;
            if change.confirm_password.as_deref() != Some(password) {
                return Err(AppError::new("error.password_mismatch"));
            }
            Some(hasher.hash(password)?)
        }
        _ => None,
    };

    if new_username.is_none() && new_display_name.is_none() && new_hash.is_none() {
        return Err(AppError::new("error.no_changes"));
    }

    let now = now_ms();
    let mut changed = false;
    db.txn(|tx| {
        let actor = crate::domain::user::Actor::new(user_id, None);
        let existing = users::verify_actor(tx, &actor)?;
        let changes_identity = new_username
            .as_ref()
            .is_some_and(|username| username != &existing.username)
            || new_display_name
                .as_ref()
                .is_some_and(|name| name != &existing.display_name);
        if changes_identity && existing.role != Role::Admin {
            return Err(AppError::new("error.admin_required"));
        }
        if let Some(username) = &new_username {
            if username != &existing.username {
                if users::find_by_username(tx, username)?.is_some() {
                    return Err(AppError::new("error.username_taken"));
                }
                users::update_username(tx, user_id, username, now)?;
                changed = true;
                // Throttle scopes are keyed by username: clear old and new scopes.
                users::reset_all_throttles(tx, user_id, &existing.username)?;
                users::reset_all_throttles(tx, user_id, username)?;
                audit::auth_event(
                    tx,
                    Some(user_id),
                    Some(username),
                    "username_changed",
                    Some(serde_json::json!({"old": existing.username})),
                    now,
                )?;
                audit::log(
                    tx,
                    Some(user_id),
                    "username_changed",
                    "user",
                    Some(&user_id.to_string()),
                    Some(serde_json::json!({"old": existing.username, "new": username})),
                    None,
                    now,
                )?;
            }
        }
        if let Some(display_name) = &new_display_name {
            let old = existing.display_name.clone();
            if display_name != &old {
                users::update_display_name(tx, user_id, display_name, now)?;
                changed = true;
                audit::log(
                    tx,
                    Some(user_id),
                    "display_name_changed",
                    "user",
                    Some(&user_id.to_string()),
                    Some(serde_json::json!({"old": old, "new": display_name})),
                    None,
                    now,
                )?;
            }
        }
        if let Some(hash) = &new_hash {
            if let Some(password) = change.new_password.as_deref() {
                let current_hash = users::password_hash(tx, user_id)?
                    .ok_or_else(|| AppError::new("error.user_missing"))?;
                if hasher.verify(password, &current_hash) {
                    return Err(AppError::new("error.password_same_as_old"));
                }
            }
            users::update_password(tx, user_id, hash, false, now)?;
            changed = true;
            audit::auth_event(
                tx,
                Some(user_id),
                Some(&existing.username),
                "password_changed",
                None,
                now,
            )?;
            audit::log(
                tx,
                Some(user_id),
                "password_changed",
                "user",
                Some(&user_id.to_string()),
                None,
                None,
                now,
            )?;
        }
        if !changed {
            return Err(AppError::new("error.no_changes"));
        }
        Ok(users::find_by_id(tx, user_id)?.expect("user exists"))
    })
}

/// Generate or rotate the one-time recovery code for a user.
pub fn generate_recovery_code(
    db: &Db,
    hasher: &PasswordHasher,
    user_id: i64,
    current_password: &str,
) -> AppResult<String> {
    require_current_password(db, hasher, user_id, current_password)?;
    let user = {
        let conn = db.lock()?;
        users::find_by_id(&conn, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?
    };
    let code = recovery_code();
    let hash = hasher.hash(&normalize_recovery_code(&code))?;
    let now = now_ms();
    db.txn(|tx| {
        users::replace_recovery_code(tx, user_id, &hash, now)?;
        audit::auth_event(
            tx,
            Some(user_id),
            Some(&user.username),
            "recovery_code_generated",
            None,
            now,
        )?;
        audit::log(
            tx,
            Some(user_id),
            "recovery_code_generated",
            "user",
            Some(&user_id.to_string()),
            None,
            None,
            now,
        )?;
        Ok(())
    })?;
    Ok(code)
}

/// Forgot-password flow: consume a recovery code and set a new password.
pub fn reset_with_recovery(
    db: &Db,
    hasher: &PasswordHasher,
    username_input: &str,
    code_input: &str,
    new_password: &str,
    confirm: &str,
) -> AppResult<()> {
    validate_password(new_password)?;
    if new_password != confirm {
        return Err(AppError::new("error.password_mismatch"));
    }
    let username = username_input.trim().to_ascii_lowercase();
    let now = now_ms();
    let scope = format!("recovery:{username}");

    let (user, code_id, code_hash) = {
        let conn = db.lock()?;
        if users::is_locked(&conn, &scope, now)? {
            return Err(AppError::new("auth.locked"));
        }
        let Some(user) = users::find_by_username(&conn, &username)? else {
            let _ = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
            return Err(AppError::new("auth.invalid_recovery"));
        };
        if !user.is_active {
            let _ = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
            return Err(AppError::new("auth.invalid_recovery"));
        }
        let Some((code_id, code_hash)) = users::active_recovery_code(&conn, user.id)? else {
            let _ = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
            return Err(AppError::new("auth.invalid_recovery"));
        };
        (user, code_id, code_hash)
    };

    if !hasher.verify(&normalize_recovery_code(code_input), &code_hash) {
        let conn = db.lock()?;
        let locked_until = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
        audit::auth_event(
            &conn,
            Some(user.id),
            Some(&username),
            "recovery_code_used",
            Some(serde_json::json!({"success": false, "locked": locked_until.is_some()})),
            now,
        )?;
        return Err(AppError::new("auth.invalid_recovery"));
    }

    {
        let conn = db.lock()?;
        let current_hash = users::password_hash(&conn, user.id)?
            .ok_or_else(|| AppError::new("error.user_missing"))?;
        if hasher.verify(new_password, &current_hash) {
            return Err(AppError::new("error.password_same_as_old"));
        }
    }

    let new_hash = hasher.hash(new_password)?;
    db.txn(|tx| {
        let current =
            users::find_by_id(tx, user.id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        if !current.is_active {
            return Err(AppError::new("auth.invalid_recovery"));
        }
        if !users::consume_recovery_code(tx, code_id, now)? {
            return Err(AppError::new("auth.invalid_recovery"));
        }
        users::update_password(tx, user.id, &new_hash, false, now)?;
        users::reset_throttle(tx, &scope)?;
        close_user_shift(
            tx,
            user.id,
            user.id,
            END_REASON_PASSWORD_RESET,
            "أُغلقت الوردية بعد استعادة كلمة المرور",
            now,
        )?;
        audit::auth_event(
            tx,
            Some(user.id),
            Some(&username),
            "recovery_code_used",
            Some(serde_json::json!({"success": true})),
            now,
        )?;
        audit::log(
            tx,
            Some(user.id),
            "password_reset_recovery",
            "user",
            Some(&user.id.to_string()),
            None,
            None,
            now,
        )?;
        Ok(())
    })
}

/// Force-end the open shift after authenticating an active user.
pub fn force_end_active_shift(
    db: &Db,
    hasher: &PasswordHasher,
    username: &str,
    password: &str,
) -> AppResult<Shift> {
    let now = now_ms();
    let normalized = username.trim().to_ascii_lowercase();
    let scope = format!("override:{normalized}");
    let approval = {
        let conn = db.lock()?;
        if users::is_locked(&conn, &scope, now)? {
            return Err(AppError::new("auth.locked"));
        }
        let user = users::find_by_username(&conn, &normalized)?;
        let valid = match user.as_ref() {
            Some(user) if user.is_active => match users::password_hash(&conn, user.id)? {
                Some(hash) => hasher.verify(password, &hash),
                None => false,
            },
            _ => false,
        };
        if !valid {
            let locked_until = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
            let _ = audit::auth_event(
                &conn,
                user.as_ref().map(|u| u.id),
                Some(&normalized),
                "approval_failed",
                Some(
                    serde_json::json!({"reason": "force_end_shift", "locked": locked_until.is_some()}),
                ),
                now,
            );
            return Err(AppError::new("auth.invalid_credentials"));
        }
        let user = user.expect("valid user");
        users::reset_throttle(&conn, &scope)?;
        user
    };
    if approval.must_change_password {
        return Err(AppError::new("must_change_password"));
    }
    db.txn(|tx| {
        let current_approval = crate::services::users::require_admin(
            tx,
            &crate::domain::user::Actor::new(approval.id, None),
        )?;
        if current_approval.must_change_password {
            return Err(AppError::new("must_change_password"));
        }
        let open =
            shifts::current_open(tx)?.ok_or_else(|| AppError::new("error.no_active_shift"))?;
        let expected = shifts::compute_expected_cash(tx, open.id)?;
        shifts::close(
            tx,
            open.id,
            None,
            expected,
            None,
            Some("أُنهيت الوردية لبدء وردية جديدة"),
            END_REASON_FORCED,
            Some(approval.id),
            now,
        )?;
        audit::log(
            tx,
            Some(approval.id),
            "shift_forced_end",
            "shift",
            Some(&open.id.to_string()),
            Some(serde_json::json!({"previous_user_id": open.user_id})),
            None,
            now,
        )?;
        shifts::find(tx, open.id)?.ok_or_else(|| AppError::new("error.shift_not_open"))
    })
}

pub fn lock(db: &Db, user_id: i64) -> AppResult<()> {
    let conn = db.lock()?;
    audit::auth_event(&conn, Some(user_id), None, "lock", None, now_ms())?;
    Ok(())
}

pub fn unlock(db: &Db, hasher: &PasswordHasher, user: &User, password: &str) -> AppResult<()> {
    let now = now_ms();
    let conn = db.lock()?;
    let current =
        users::find_by_id(&conn, user.id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
    if !current.is_active {
        return Err(AppError::new("auth.inactive"));
    }
    if current.must_change_password {
        return Err(AppError::new("must_change_password"));
    }
    let scope = format!("unlock:{}", current.username);
    if users::is_locked(&conn, &scope, now)? {
        return Err(AppError::new("auth.locked"));
    }
    let ok = match users::password_hash(&conn, user.id)? {
        Some(hash) => hasher.verify(password, &hash),
        None => false,
    };
    if !ok {
        let locked_until = users::record_throttle_failure(&conn, &scope, now, 5, 60)?;
        audit::auth_event(
            &conn,
            Some(user.id),
            Some(&current.username),
            "unlock_failed",
            Some(serde_json::json!({"locked": locked_until.is_some()})),
            now,
        )?;
        return Err(AppError::new("auth.wrong_password"));
    }
    users::reset_throttle(&conn, &scope)?;
    audit::auth_event(
        &conn,
        Some(user.id),
        Some(&current.username),
        "unlock",
        None,
        now,
    )?;
    Ok(())
}

/// End the current shift and audit the logout. Used by the logout button.
pub fn close_current_shift(
    db: &Db,
    user: &User,
    shift_id: i64,
    counted_cash_minor: Option<i64>,
    note: Option<&str>,
    reason: &str,
) -> AppResult<crate::domain::shift::ShiftSummary> {
    let now = now_ms();
    db.txn(|tx| {
        let open =
            shifts::current_open(tx)?.ok_or_else(|| AppError::new("error.no_active_shift"))?;
        if open.id != shift_id || open.user_id != user.id {
            return Err(AppError::new("error.shift_mismatch"));
        }
        let expected = shifts::compute_expected_cash(tx, open.id)?;
        let variance = match counted_cash_minor {
            Some(counted) => Some(
                counted
                    .checked_sub(expected)
                    .ok_or_else(|| AppError::new("error.numeric_overflow"))?,
            ),
            None => None,
        };
        shifts::close(
            tx,
            open.id,
            counted_cash_minor,
            expected,
            variance,
            note,
            reason,
            Some(user.id),
            now,
        )?;
        audit::auth_event(
            tx,
            Some(user.id),
            Some(&user.username),
            "logout",
            Some(serde_json::json!({"shift_id": open.id, "reason": reason})),
            now,
        )?;
        audit::log(
            tx,
            Some(user.id),
            "shift_closed",
            "shift",
            Some(&open.id.to_string()),
            Some(serde_json::json!({
                "expected_cash_minor": expected,
                "counted_cash_minor": counted_cash_minor,
                "variance_minor": variance,
                "reason": reason
            })),
            Some(open.id),
            now,
        )?;
        let closed =
            shifts::find(tx, open.id)?.ok_or_else(|| AppError::new("error.shift_not_open"))?;
        shifts::summary(tx, closed)
    })
}

/// Used by admin flows that force another user's session to end.
pub fn close_user_shift(
    conn: &Connection,
    user_id: i64,
    actor_id: i64,
    reason: &str,
    note: &str,
    now: i64,
) -> AppResult<Option<i64>> {
    let Some(open) = shifts::current_open(conn)? else {
        return Ok(None);
    };
    if open.user_id != user_id {
        return Ok(None);
    }
    let expected = shifts::compute_expected_cash(conn, open.id)?;
    shifts::close(
        conn,
        open.id,
        None,
        expected,
        None,
        Some(note),
        reason,
        Some(actor_id),
        now,
    )?;
    audit::log(
        conn,
        Some(actor_id),
        "shift_forced_end",
        "shift",
        Some(&open.id.to_string()),
        Some(serde_json::json!({"user_id": user_id, "reason": reason})),
        None,
        now,
    )?;
    Ok(Some(open.id))
}

/// Called by admin password reset; must run inside a transaction.
pub fn reset_password_for_user(
    conn: &Connection,
    hasher: &PasswordHasher,
    target: &User,
    actor_id: i64,
    now: i64,
) -> AppResult<String> {
    let temporary = crate::services::password::temporary_password();
    let hash = hasher.hash(&temporary)?;
    replace_user_password(conn, target.id, &hash, true, now)?;
    close_user_shift(
        conn,
        target.id,
        actor_id,
        END_REASON_PASSWORD_RESET,
        "أُنهيت الوردية بعد إعادة تعيين كلمة المرور",
        now,
    )?;
    audit::auth_event(
        conn,
        Some(target.id),
        Some(&target.username),
        "password_reset",
        Some(serde_json::json!({"by": actor_id})),
        now,
    )?;
    audit::log(
        conn,
        Some(actor_id),
        "password_reset",
        "user",
        Some(&target.id.to_string()),
        Some(serde_json::json!({"username": target.username})),
        None,
        now,
    )?;
    Ok(temporary)
}
