use crate::data::audit::{self as audit_repo, AuditEvent, AuditFilter};
use crate::data::db::Db;
use crate::domain::errors::AppResult;
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;

pub fn log_event(
    db: &Db,
    actor: Option<i64>,
    action: &str,
    entity_type: &str,
    entity_id: Option<&str>,
    details: Option<serde_json::Value>,
    shift_id: Option<i64>,
) -> AppResult<()> {
    let conn = db.lock()?;
    audit_repo::log(
        &conn,
        actor,
        action,
        entity_type,
        entity_id,
        details,
        shift_id,
        now_ms(),
    )
}

pub fn list_events(actor: &Actor, db: &Db, filter: AuditFilter) -> AppResult<Vec<AuditEvent>> {
    actor.require_admin()?;
    let conn = db.lock()?;
    audit_repo::list(&conn, &filter)
}
