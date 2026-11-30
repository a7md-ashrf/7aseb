use std::path::{Path, PathBuf};

use crate::data::audit;
use crate::data::db::{self as db_mod, Db};
use crate::domain::errors::{err_detail, AppError, AppResult};
use crate::domain::settings::Settings;
use crate::domain::user::Actor;
use crate::platform::clock::now_ms;
use crate::platform::paths::Paths;
use crate::services::password::PasswordHasher;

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
    std::fs::create_dir_all(dir).map_err(|e| {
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
                && entry.file_name().to_string_lossy().ends_with(".sqlite3")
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
        if !name.starts_with("haseb-") && !name.starts_with("safety-") {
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
        if !name.starts_with("haseb-") || !name.ends_with(".sqlite3") {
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

pub fn restore(
    actor: &Actor,
    db: &Db,
    hasher: &PasswordHasher,
    settings: &Settings,
    paths: &Paths,
    backup_path: &Path,
    current_password: &str,
) -> AppResult<PathBuf> {
    crate::services::users::require_active_user(db, actor)?;
    crate::services::auth::require_current_password(db, hasher, actor.user_id, current_password)?;
    db_mod::validate_backup_file(backup_path)?;

    let dir = backup_dir(settings, paths);
    ensure_dir(&dir)?;
    let safety = dir.join(format!("safety-before-restore-{}.sqlite3", timestamp()));
    db.backup_to(&safety)?;
    db_mod::validate_backup_file(&safety)?;

    db_mod::restore_backup(db, backup_path)?;

    // Audit each restore in the restored database.
    let conn = db.lock()?;
    let actor_exists: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM users WHERE id = ?1",
            [actor.user_id],
            |row| row.get::<_, i64>(0),
        )
        .map(|count| count > 0)
        .unwrap_or(false);
    let _ = audit::log(
        &conn,
        if actor_exists {
            Some(actor.user_id)
        } else {
            None
        },
        "backup_restored",
        "backup",
        Some(&backup_path.to_string_lossy()),
        Some(serde_json::json!({
            "safety_copy": safety.to_string_lossy(),
            "restored_from": backup_path.to_string_lossy()
        })),
        None,
        now_ms(),
    );
    Ok(safety)
}

pub fn format_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
