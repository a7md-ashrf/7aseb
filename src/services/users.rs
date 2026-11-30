use rusqlite::Connection;

use crate::data::db::Db;
use crate::data::{audit, users};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::shift::END_REASON_FORCED;
use crate::domain::user::{validate_display_name, validate_username, Actor, User};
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

/// DB-verified active-user gate: rejects stale actors whose user was deleted
/// or deactivated after their session was created.
pub fn require_active_user(db: &Db, actor: &Actor) -> AppResult<()> {
    let conn = db.lock()?;
    users::verify_actor(&conn, actor)?;
    Ok(())
}

pub fn list(actor: &Actor, db: &Db) -> AppResult<Vec<User>> {
    require_active_user(db, actor)?;
    let conn = db.lock()?;
    users::list(&conn)
}

pub fn create(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    username: &str,
    display_name: &str,
) -> AppResult<(User, String)> {
    require_active_user(db, actor)?;
    let username = validate_username(username)?;
    let display_name = validate_display_name(display_name)?;
    let temporary = temporary_password();
    let hash = hasher.hash(&temporary)?;
    let now = now_ms();

    let user_id = db.txn(|tx| {
        if users::find_by_username(tx, &username)?.is_some() {
            return Err(AppError::new("error.username_taken"));
        }
        let id = users::insert(
            tx,
            users::NewUser {
                username: &username,
                display_name: &display_name,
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
                "display_name": display_name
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

pub fn reset_password(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    user_id: i64,
) -> AppResult<String> {
    require_active_user(db, actor)?;
    if actor.user_id == user_id {
        return Err(AppError::new("error.use_account_page"));
    }
    let now = now_ms();
    db.txn(|tx| {
        let target =
            users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        crate::services::auth::reset_password_for_user(tx, hasher, &target, actor.user_id, now)
    })
}

pub fn set_active(actor: &Actor, db: &Db, user_id: i64, active: bool) -> AppResult<()> {
    require_active_user(db, actor)?;
    if !active && actor.user_id == user_id {
        return Err(AppError::new("error.self_deactivate"));
    }
    let now = now_ms();
    db.txn(|tx| {
        let target =
            users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        if !active && target.is_active && users::count_active_users(tx)? <= 1 {
            return Err(AppError::new("error.last_active_user"));
        }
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

pub fn force_logout(actor: &Actor, db: &Db, user_id: i64) -> AppResult<bool> {
    require_active_user(db, actor)?;
    if actor.user_id == user_id {
        return Err(AppError::new("error.self_deactivate"));
    }
    let now = now_ms();
    db.txn(|tx| {
        let target =
            users::find_by_id(tx, user_id)?.ok_or_else(|| AppError::new("error.user_missing"))?;
        let closed = close_user_shift(
            tx,
            user_id,
            actor.user_id,
            END_REASON_FORCED,
            "أُنهيت الوردية قسرياً",
            now,
        )?;
        audit::log(
            tx,
            Some(actor.user_id),
            "force_logout",
            "user",
            Some(&user_id.to_string()),
            Some(serde_json::json!({"username": target.username, "closed_shift": closed})),
            actor.shift_id,
            now,
        )?;
        Ok(closed.is_some())
    })
}
