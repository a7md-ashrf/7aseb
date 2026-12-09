use std::path::Path;

use crate::data::db::Db;
use crate::data::{audit, settings as settings_repo};
use crate::domain::errors::{AppError, AppResult};
use crate::domain::settings::Settings;
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;

pub fn load(db: &Db) -> AppResult<Settings> {
    let conn = db.lock()?;
    settings_repo::load(&conn)
}

pub fn ensure_default_backup_dir(db: &Db, default_dir: &Path) -> AppResult<Settings> {
    let mut settings = load(db)?;
    if settings.backup_dir.trim().is_empty() {
        settings.backup_dir = default_dir.to_string_lossy().into_owned();
        let conn = db.lock()?;
        settings_repo::upsert(&conn, "backup_dir", &settings.backup_dir, None, now_ms())?;
    }
    Ok(settings)
}

pub fn validate(settings: &Settings) -> AppResult<()> {
    if !matches!(settings.language.as_str(), "ar" | "en") {
        return Err(AppError::new("error.language_invalid"));
    }
    if !(0..=3650).contains(&settings.return_window_days) {
        return Err(AppError::new("error.return_window"));
    }
    if !(0..=240).contains(&settings.auto_lock_minutes) {
        return Err(AppError::new("error.auto_lock"));
    }
    if !(0..=10_000).contains(&settings.tax_rate_bps) || settings.tax_rate_bps % 100 != 0 {
        return Err(AppError::new("error.tax_rate"));
    }
    if settings.tax_enabled && settings.tax_rate_bps <= 0 {
        return Err(AppError::new("error.tax_rate"));
    }
    if !(1..=365).contains(&settings.backup_retention) {
        return Err(AppError::new("error.backup_retention"));
    }
    let receipt_prefix = settings.receipt_prefix.trim();
    if receipt_prefix.is_empty() {
        return Err(AppError::new("error.receipt_prefix"));
    }
    // AUD-12: returns use hardcoded prefix "RET"; a sale prefix of "RET"
    // collides visually. Reject case-insensitively.
    if receipt_prefix.eq_ignore_ascii_case("RET") {
        return Err(AppError::new("error.receipt_prefix"));
    }
    // Reject prefix characters that would break `PREFIX-YYYYMMDD-NNNN`.
    if !receipt_prefix
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(AppError::new("error.receipt_prefix"));
    }
    if !(58..=120).contains(&settings.receipt_width_mm) {
        return Err(AppError::new("error.receipt_width"));
    }
    Ok(())
}

pub fn update(actor: &Actor, db: &Db, new_settings: &Settings) -> AppResult<Settings> {
    validate(new_settings)?;
    let now = now_ms();
    db.txn(|tx| {
        crate::services::users::require_admin(tx, actor)?;
        let old = settings_repo::load(tx)?;
        let old_map = old.as_map();
        let new_map = new_settings.as_map();
        for (key, new_value) in &new_map {
            let old_value = old_map.get(key).cloned().unwrap_or_default();
            if &old_value != new_value {
                settings_repo::upsert(tx, key, new_value, Some(actor.user_id), now)?;
                audit::log(
                    tx,
                    Some(actor.user_id),
                    "setting_changed",
                    "setting",
                    Some(key),
                    Some(serde_json::json!({"old": old_value, "new": new_value})),
                    actor.shift_id,
                    now,
                )?;
            }
        }
        Ok(new_settings.clone())
    })
}

/// Language is a per-device preference and can be changed by any signed-in user.
pub fn set_language(db: &Db, actor: Option<&Actor>, language: &str) -> AppResult<()> {
    if !matches!(language, "ar" | "en") {
        return Err(AppError::new("error.language_invalid"));
    }
    let now = now_ms();
    db.txn(|tx| {
        if let Some(actor) = actor {
            crate::data::users::verify_actor(tx, actor)?;
        }
        let old = tx
            .query_row(
                "SELECT value FROM settings WHERE key = 'language'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap_or_default();
        settings_repo::upsert(tx, "language", language, actor.map(|a| a.user_id), now)?;
        if old != language {
            audit::log(
                tx,
                actor.map(|a| a.user_id),
                "language_changed",
                "setting",
                Some("language"),
                Some(serde_json::json!({"old": old, "new": language})),
                actor.and_then(|a| a.shift_id),
                now,
            )?;
        }
        Ok(())
    })
}
