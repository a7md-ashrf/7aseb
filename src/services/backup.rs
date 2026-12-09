use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};

use crate::data::audit;
use crate::data::db::{self as db_mod, Db};
use crate::domain::errors::{err_detail, AppError, AppResult};
use crate::domain::settings::Settings;
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;
use crate::platform::paths::Paths;
use crate::services::password::{decode_pepper, PasswordHasher};

#[derive(Debug, Clone, PartialEq)]
pub struct BackupInfo {
    pub path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub modified_ms: i64,
}

pub fn backup_dir(settings: &Settings, paths: &Paths) -> PathBuf {
    if settings.backup_dir.trim().is_empty() {
        paths.backup_dir.clone()
    } else {
        PathBuf::from(settings.backup_dir.trim())
    }
}

fn ensure_dir(dir: &Path) -> AppResult<()> {
    crate::platform::paths::create_private_dir(dir).map_err(|e| {
        err_detail(
            "error.backup_dir",
            format!("could not create {}: {e}", dir.display()),
        )
    })
}

fn timestamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S-%3f").to_string()
}

pub fn create_backup(
    db: &Db,
    settings: &Settings,
    paths: &Paths,
    reason: &str,
    actor: Option<i64>,
    shift_id: Option<i64>,
) -> AppResult<PathBuf> {
    // AUD-12: backups contain all user Argon2id hashes; a manual backup
    // (`actor = Some`) requires an active user. Startup `auto_daily` passes None.
    if let Some(id) = actor {
        crate::services::users::require_admin_db(db, &Actor::new(id, None))?;
    }
    let dir = backup_dir(settings, paths);
    ensure_dir(&dir)?;
    let stamp = timestamp();
    let suffix = if reason.is_empty() {
        String::new()
    } else {
        format!("-{reason}")
    };
    let destination = dir.join(format!("haseb-{stamp}{suffix}.sqlite3"));
    if let Err(error) = db
        .backup_to(&destination)
        .and_then(|()| db_mod::validate_backup_file(&destination))
    {
        // A partial/invalid file must not make auto_daily believe that today's
        // backup already succeeded.
        let _ = std::fs::remove_file(&destination);
        return Err(error);
    }
    prune(&dir, settings.backup_retention)?;

    let conn = db.lock()?;
    let now = now_ms();
    audit::log(
        &conn,
        actor,
        "backup_created",
        "backup",
        Some(&destination.to_string_lossy()),
        Some(serde_json::json!({"reason": reason})),
        shift_id,
        now,
    )?;
    Ok(destination)
}

pub fn auto_daily(db: &Db, settings: &Settings, paths: &Paths) -> AppResult<Option<PathBuf>> {
    if !settings.auto_backup_daily {
        return Ok(None);
    }
    let dir = backup_dir(settings, paths);
    ensure_dir(&dir)?;
    let today = chrono::Local::now().format("%Y%m%d").to_string();
    let prefix = format!("haseb-{today}-");
    let already = std::fs::read_dir(&dir)
        .map_err(AppError::from)?
        .filter_map(|entry| entry.ok())
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(prefix.as_str())
                && entry
                    .file_name()
                    .to_string_lossy()
                    .ends_with("-daily.sqlite3")
        });
    if already {
        return Ok(None);
    }
    create_backup(db, settings, paths, "daily", None, None).map(Some)
}

pub fn list(settings: &Settings, paths: &Paths) -> AppResult<Vec<BackupInfo>> {
    let dir = backup_dir(settings, paths);
    ensure_dir(&dir)?;
    let mut backups = Vec::new();
    for entry in std::fs::read_dir(&dir).map_err(AppError::from)? {
        let entry = entry.map_err(AppError::from)?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("haseb-")
            && !name.starts_with("safety-")
            && !name.starts_with("pre-migration-")
        {
            continue;
        }
        if !name.ends_with(".sqlite3") {
            continue;
        }
        let metadata = entry.metadata().map_err(AppError::from)?;
        let modified_ms = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or_default();
        backups.push(BackupInfo {
            path,
            file_name: name,
            size_bytes: metadata.len(),
            modified_ms,
        });
    }
    backups.sort_by_key(|b| std::cmp::Reverse(b.modified_ms));
    Ok(backups)
}

fn prune(dir: &Path, retention: i64) -> AppResult<()> {
    let retention = retention.clamp(1, 365) as usize;
    let mut files: Vec<(i64, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(AppError::from)? {
        let entry = entry.map_err(AppError::from)?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("haseb-")
            || name.starts_with("safety-")
            || name.starts_with("pre-migration-"))
            || !name.ends_with(".sqlite3")
        {
            continue;
        }
        let modified = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or_default();
        files.push((modified, path));
    }
    files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    for (_, path) in files.into_iter().skip(retention) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

pub fn validate(path: &Path) -> AppResult<()> {
    db_mod::validate_backup_file(path)
}

/// A backup may be bound to an Argon2 pepper that lives only in the environment.
/// Check before replacing the live DB so a restore cannot brick the next start.
fn backup_pepper_info(path: &Path) -> AppResult<(bool, Option<String>)> {
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| err_detail("error.backup_invalid", e.to_string()))?;
    let marker: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key = 'password_pepper_enabled'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| err_detail("error.backup_invalid", e.to_string()))?;
    let verifier: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key = 'pepper_verifier'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| err_detail("error.backup_invalid", e.to_string()))?;
    Ok((marker.as_deref() == Some("1"), verifier))
}

const RESTORE_MARKER_PREFIX: &str = "pending-restore-";

/// Persist the audit intent before replacing the database. The marker lives in
/// the default data dir (not the user-chosen backup dir), so it survives a
/// restore that also changes the backup-dir setting.
fn write_restore_marker(
    paths: &Paths,
    actor: &Actor,
    backup_path: &Path,
    safety: &Path,
) -> AppResult<PathBuf> {
    ensure_dir(&paths.backup_dir)?;
    let marker = paths
        .backup_dir
        .join(format!("{RESTORE_MARKER_PREFIX}{}.json", timestamp()));
    let payload = serde_json::json!({
        "actor_user_id": actor.user_id,
        "backup_path": backup_path.to_string_lossy(),
        "detail": {
            "safety_copy": safety.to_string_lossy(),
            "restored_from": backup_path.to_string_lossy()
        },
        "at": now_ms(),
    });
    let bytes = serde_json::to_vec(&payload)
        .map_err(|error| err_detail("error.backup_dir", error.to_string()))?;
    std::fs::write(&marker, bytes).map_err(AppError::from)?;
    Ok(marker)
}

/// Flush markers created before a restore into the restored database. Called
/// at startup, after migrations, so the audit row is written against the
/// restored schema instead of the pre-restore one.
pub fn flush_pending_restore_audit(db: &Db, paths: &Paths) -> AppResult<()> {
    let Ok(entries) = std::fs::read_dir(&paths.backup_dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_marker = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(RESTORE_MARKER_PREFIX) && name.ends_with(".json"));
        if !is_marker {
            continue;
        }
        let value: serde_json::Value = match std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
        {
            Some(value) => value,
            None => {
                tracing::warn!(path = %path.display(), "invalid pending restore marker; leaving it for inspection");
                continue;
            }
        };
        let actor_id = value.get("actor_user_id").and_then(|value| value.as_i64());
        {
            let conn = db.lock()?;
            let actor_exists = match actor_id {
                Some(id) => {
                    conn.query_row("SELECT COUNT(*) FROM users WHERE id = ?1", [id], |row| {
                        row.get::<_, i64>(0)
                    })
                    .map_err(AppError::from)?
                        > 0
                }
                None => false,
            };
            audit::log(
                &conn,
                if actor_exists { actor_id } else { None },
                "backup_restored",
                "backup",
                value.get("backup_path").and_then(|value| value.as_str()),
                Some(
                    value
                        .get("detail")
                        .cloned()
                        .unwrap_or_else(|| serde_json::json!({})),
                ),
                None,
                value
                    .get("at")
                    .and_then(|value| value.as_i64())
                    .unwrap_or_else(now_ms),
            )?;
        }
        std::fs::remove_file(&path).map_err(AppError::from)?;
    }
    Ok(())
}

pub fn restore(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    settings: &Settings,
    paths: &Paths,
    backup_path: &Path,
    current_password: &str,
) -> AppResult<PathBuf> {
    crate::services::users::require_admin_db(db, actor)?;
    crate::services::auth::require_current_password(db, hasher, actor.user_id, current_password)?;
    db_mod::validate_backup_file(backup_path)?;
    let (requires_pepper, verifier) = backup_pepper_info(backup_path)?;
    if requires_pepper {
        let pepper = std::env::var("HASEB_PASSWORD_PEPPER")
            .ok()
            .filter(|value| !value.trim().is_empty());
        let decoded = pepper
            .as_deref()
            .and_then(|value| decode_pepper(value).ok().flatten());
        let Some(decoded) = decoded else {
            return Err(err_detail(
                "error.pepper_missing",
                "backup requires HASEB_PASSWORD_PEPPER; set it before restoring",
            ));
        };
        if let Some(verifier) = verifier {
            let candidate = PasswordHasher::new(Some(decoded));
            if !candidate.verify(crate::services::password::PEPPER_VERIFIER_TEXT, &verifier) {
                return Err(AppError::new("error.pepper_mismatch"));
            }
        } else {
            tracing::warn!(
                "backup has no pepper verifier; cannot prove the supplied pepper is correct"
            );
        }
    }

    let dir = backup_dir(settings, paths);
    ensure_dir(&dir)?;
    let safety = dir.join(format!("safety-before-restore-{}.sqlite3", timestamp()));
    db.backup_to(&safety)?;
    db_mod::validate_backup_file(&safety)?;
    // The restored DB replaces every row, so record the intent on disk first
    // and flush it into the restored DB at the next startup.
    let marker = write_restore_marker(paths, actor, backup_path, &safety)?;

    if let Err(error) = db_mod::restore_backup(db, backup_path) {
        // No restore happened: don't leave a marker that would produce a
        // false audit row on the next startup.
        let _ = std::fs::remove_file(&marker);
        return Err(error);
    }
    Ok(safety)
}

pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{} MB", (bytes + 512 * 1024) / (1024 * 1024))
    } else if bytes >= 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{bytes} B")
    }
}
