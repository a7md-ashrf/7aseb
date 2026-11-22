use crate::data::db::Db;
use crate::data::{shifts, users};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::shift::{ShiftSummary, END_REASON_LOGOUT};
use crate::domain::user::Actor;

pub fn close_current(
    db: &Db,
    actor: &Actor,
    counted_cash_minor: Option<i64>,
    note: Option<&str>,
) -> AppResult<ShiftSummary> {
    let shift_id = actor.require_shift()?;
    let user = {
        let conn = db.lock()?;
        users::find_by_id(&conn, actor.user_id)?
            .ok_or_else(|| AppError::new("error.user_missing"))?
    };
    crate::services::auth::close_current_shift(
        db,
        &user,
        shift_id,
        counted_cash_minor,
        note,
        END_REASON_LOGOUT,
    )
}

pub fn summaries(
    db: &Db,
    actor: &Actor,
    user_id: Option<i64>,
    limit: i64,
) -> AppResult<Vec<ShiftSummary>> {
    let conn = db.lock()?;
    let list = if actor.role.is_admin() {
        match user_id {
            Some(id) => shifts::list_for_user(&conn, id, limit)?,
            None => shifts::list_all(&conn, limit)?,
        }
    } else {
        shifts::list_for_user(&conn, actor.user_id, limit)?
    };
    list.into_iter()
        .map(|shift| shifts::summary(&conn, shift))
        .collect()
}

/// Preview the expected cash for the currently open shift.
pub fn current_summary(db: &Db, actor: &Actor) -> AppResult<Option<ShiftSummary>> {
    let conn = db.lock()?;
    let Some(shift) = shifts::current_open(&conn)? else {
        return Ok(None);
    };
    if !actor.role.is_admin() && shift.user_id != actor.user_id {
        return Err(AppError::new("error.forbidden"));
    }
    Ok(Some(shifts::summary(&conn, shift)?))
}
