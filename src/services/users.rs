use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use crate::data::db::Db;
use crate::data::{audit, users};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::shift::END_REASON_FORCED;
use crate::domain::user::{validate_display_name, validate_username, Actor, Role, User};
use crate::platform::clock::now_ms;
use crate::services::auth::close_user_shift;
use crate::services::password::{temporary_password, PasswordHasher};

pub fn replace_user_password(
    conn: &Connection,
    user_id: i64,
    hash: &str,
    must_change: bool,
    now: i64,
) -> AppResult<()> {
    users::update_password(conn, user_id, hash, must_change, now)
}

/// DB-verified active-user gate for read paths and internal callers.
pub fn require_active_user(db: &Db, actor: &Actor) -> AppResult<()> {
    let conn = db.lock()?;
    users::verify_actor(&conn, actor)?;
    Ok(())
}

/// Authorize using the current database role, never a stale session role.
pub fn require_role(conn: &Connection, actor: &Actor, role: Role) -> AppResult<User> {
    let user = users::verify_actor(conn, actor)?;
    if user.role != role {
        return Err(AppError::new(match role {
            Role::Admin => "error.admin_required",
            Role::Cashier => "error.cashier_required",
        }));
    }
    Ok(user)
}

pub fn require_admin(conn: &Connection, actor: &Actor) -> AppResult<User> {
    require_role(conn, actor, Role::Admin)
}

pub fn require_admin_db(db: &Db, actor: &Actor) -> AppResult<User> {
    let conn = db.lock()?;
    require_admin(&conn, actor)
}

/// Cashiers may only report on their own financial activity; admins may
/// request any (or no) cashier filter.
pub fn scoped_report_user(
    conn: &Connection,
    actor: &Actor,
    requested: Option<i64>,
) -> AppResult<Option<i64>> {
    let user = users::verify_actor(conn, actor)?;
    if user.role.is_admin() {
        Ok(requested)
    } else {
        Ok(Some(user.id))
    }
}

fn ensure_not_last_admin(
    conn: &Connection,
    target: &User,
    next_role: Role,
    next_active: bool,
) -> AppResult<()> {
    let removes_admin =
        target.is_active && target.role.is_admin() && (!next_role.is_admin() || !next_active);
    if removes_admin && users::count_active_admins(conn)? <= 1 {
        return Err(AppError::new("error.last_admin"));
    }
    Ok(())
}

pub fn list(actor: &Actor, db: &Db) -> AppResult<Vec<User>> {
    require_admin_db(db, actor)?;
    let conn = db.lock()?;
    users::list(&conn)
}

pub fn create(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    username: &str,
    display_name: &str,
    role: Role,
) -> AppResult<(User, String)> {
    let username = validate_username(username)?;
    let display_name = validate_display_name(display_name)?;
    let temporary = temporary_password();
    let hash = hasher.hash(&temporary)?;
    let now = now_ms();

    let user_id = db.txn(|tx| {
        require_admin(tx, actor)?;
        if users::find_by_username(tx, &username)?.is_some() {
            return Err(AppError::new("error.username_taken"));
        }
        let id = users::insert(
            tx,
            users::NewUser {
                username: &username,
                display_name: &display_name,
                role,
                password_hash: &hash,
                must_change_password: true,
                created_by: Some(actor.user_id),
            },
            now,
        )?;
        audit::log(
            tx,
            Some(actor.user_id),
            "user_created",
            "user",
            Some(&id.to_string()),
            Some(serde_json::json!({
                "username": username,
                "display_name": display_name,
                "role": role.as_str()
            })),
            actor.shift_id,
            now,
        )?;
        Ok(id)
    })?;

    let conn = db.lock()?;
    let user =
        users::find_by_id(&conn, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
    Ok((user, temporary))
}

pub fn update_user(
    actor: &Actor,
    db: &Db,
    user_id: i64,
    username: &str,
    display_name: &str,
    role: Role,
) -> AppResult<User> {
    let username = validate_username(username)?;
    let display_name = validate_display_name(display_name)?;
    let now = now_ms();
    db.txn(|tx| {
        require_admin(tx, actor)?;
        let target =
            users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        if target.id == actor.user_id && !role.is_admin() {
            return Err(AppError::new("error.self_role_change"));
        }
        ensure_not_last_admin(tx, &target, role, target.is_active)?;
        if users::find_by_username(tx, &username)?.is_some_and(|u| u.id != user_id) {
            return Err(AppError::new("error.username_taken"));
        }
        if target.username != username {
            users::update_username(tx, user_id, &username, now)?;
            users::reset_all_throttles(tx, user_id, &target.username)?;
            users::reset_all_throttles(tx, user_id, &username)?;
        }
        if target.display_name != display_name {
            users::update_display_name(tx, user_id, &display_name, now)?;
        }
        if target.role != role {
            users::update_role(tx, user_id, role, now)?;
        }
        audit::log(
            tx,
            Some(actor.user_id),
            "user_updated",
            "user",
            Some(&user_id.to_string()),
            Some(serde_json::json!({
                "old_username": target.username,
                "new_username": username,
                "old_display_name": target.display_name,
                "new_display_name": display_name,
                "old_role": target.role.as_str(),
                "new_role": role.as_str()
            })),
            actor.shift_id,
            now,
        )?;
        users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))
    })
}

pub fn review_roles(actor: &Actor, db: &Db, assignments: &[(i64, Role)]) -> AppResult<()> {
    let now = now_ms();
    db.txn(|tx| {
        require_admin(tx, actor)?;
        let existing = users::list(tx)?;
        let expected: HashSet<i64> = existing.iter().map(|u| u.id).collect();
        let mut seen = HashSet::new();
        let mut roles = HashMap::new();
        for (user_id, role) in assignments {
            if !expected.contains(user_id) || !seen.insert(*user_id) {
                return Err(AppError::new("error.role_review_invalid"));
            }
            roles.insert(*user_id, *role);
        }
        if seen.len() != existing.len() {
            return Err(AppError::new("error.role_review_invalid"));
        }
        if !existing.is_empty()
            && !existing
                .iter()
                .any(|u| u.is_active && roles.get(&u.id).is_some_and(|r| r.is_admin()))
        {
            return Err(AppError::new("error.last_admin"));
        }
        for user in existing {
            let role = roles[&user.id];
            if user.id == actor.user_id && !role.is_admin() {
                return Err(AppError::new("error.self_role_change"));
            }
            ensure_not_last_admin(tx, &user, role, user.is_active)?;
            if user.role != role {
                users::update_role(tx, user.id, role, now)?;
                audit::log(
                    tx,
                    Some(actor.user_id),
                    "user_role_changed",
                    "user",
                    Some(&user.id.to_string()),
                    Some(serde_json::json!({
                        "username": user.username,
                        "old_role": user.role.as_str(),
                        "new_role": role.as_str()
                    })),
                    actor.shift_id,
                    now,
                )?;
            }
        }
        tx.execute(
            "INSERT INTO app_meta(key, value) VALUES ('rbac_role_review_pending', '0')
             ON CONFLICT(key) DO UPDATE SET value = '0'",
            [],
        )
        .map_err(AppError::from)?;
        audit::log(
            tx,
            Some(actor.user_id),
            "rbac_role_review_completed",
            "system",
            None,
            None,
            actor.shift_id,
            now,
        )?;
        Ok(())
    })
}

pub fn role_review_pending(db: &Db) -> AppResult<bool> {
    Ok(db.meta_get("rbac_role_review_pending")?.as_deref() == Some("1"))
}

pub fn reset_password(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    user_id: i64,
) -> AppResult<String> {
    if actor.user_id == user_id {
        return Err(AppError::new("error.use_account_page"));
    }
    let now = now_ms();
    db.txn(|tx| {
        require_admin(tx, actor)?;
        let target =
            users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        crate::services::auth::reset_password_for_user(tx, hasher, &target, actor.user_id, now)
    })
}

pub fn set_active(actor: &Actor, db: &Db, user_id: i64, active: bool) -> AppResult<()> {
    if !active && actor.user_id == user_id {
        return Err(AppError::new("error.self_deactivate"));
    }
    let now = now_ms();
    db.txn(|tx| {
        require_admin(tx, actor)?;
        let target =
            users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        ensure_not_last_admin(tx, &target, target.role, active)?;
        users::set_active(tx, user_id, active, now)?;
        if !active {
            close_user_shift(
                tx,
                user_id,
                actor.user_id,
                END_REASON_FORCED,
                "أُنهيت الوردية لأن الحساب تم تعطيله",
                now,
            )?;
            audit::auth_event(
                tx,
                Some(user_id),
                Some(&target.username),
                "account_deactivated",
                Some(serde_json::json!({"by": actor.user_id})),
                now,
            )?;
        }
        audit::log(
            tx,
            Some(actor.user_id),
            if active {
                "user_activated"
            } else {
                "user_deactivated"
            },
            "user",
            Some(&user_id.to_string()),
            Some(serde_json::json!({"username": target.username})),
            actor.shift_id,
            now,
        )?;
        Ok(())
    })
}
