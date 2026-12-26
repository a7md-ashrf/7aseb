use crate::data::db::Db;
use crate::data::shifts;
use crate::domain::errors::AppResult;
use crate::domain::shift::ShiftSummary;
use crate::domain::user::Actor;

pub fn summaries(
    db: &Db,
    actor: &Actor,
    user_id: Option<i64>,
    from: i64,
    to: i64,
    limit: i64,
) -> AppResult<Vec<ShiftSummary>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let user_id = crate::services::users::scoped_report_user(&conn, actor, user_id)?;
    let list = match user_id {
        Some(id) => shifts::list_for_user(&conn, id, from, to, limit)?,
        None => shifts::list_all(&conn, from, to, limit)?,
    };
    list.into_iter()
        .map(|shift| shifts::summary(&conn, shift))
        .collect()
}

/// Preview the expected cash for the currently open shift.
pub fn current_summary(db: &Db, actor: &Actor) -> AppResult<Option<ShiftSummary>> {
    crate::services::users::require_active_user(db, actor)?;
    let conn = db.lock()?;
    let Some(shift) = shifts::current_open(&conn)? else {
        return Ok(None);
    };
    Ok(Some(shifts::summary(&conn, shift)?))
}
