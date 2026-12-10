use std::path::{Path, PathBuf};

use crate::domain::errors::{err_detail, AppError, AppResult};

/// Resolved locations used by the application.
#[derive(Debug, Clone)]
pub struct Paths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub backup_dir: PathBuf,
    pub log_dir: PathBuf,
    pub lock_path: PathBuf,
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| PathBuf::from(shellexpand_home(&v)))
}

fn shellexpand_home(input: &str) -> String {
    if let Some(rest) = input.strip_prefix("~/") {
        if let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()) {
            return home.join(rest).to_string_lossy().into_owned();
        }
    }
    input.to_string()
}

#[allow(clippy::needless_return)]
fn os_default_data_dir() -> AppResult<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let base =
            directories::BaseDirs::new().ok_or_else(|| AppError::new("error.no_home_dir"))?;
        return Ok(base.home_dir().join("Library/Application Support/7aseb"));
    }
    #[cfg(target_os = "windows")]
    {
        let base =
            directories::BaseDirs::new().ok_or_else(|| AppError::new("error.no_home_dir"))?;
        return Ok(base.data_dir().join("7aseb"));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let base =
            directories::BaseDirs::new().ok_or_else(|| AppError::new("error.no_home_dir"))?;
        Ok(base.data_dir().join("7aseb"))
    }
}

impl Paths {
    /// Resolve data/db/backup/log paths from the environment or OS defaults.
    pub fn resolve() -> AppResult<Self> {
        let data_dir = match env_path("HASEB_DATA_DIR") {
            Some(p) => p,
            None => os_default_data_dir()?,
        };
        let db_path = env_path("HASEB_DB_PATH").unwrap_or_else(|| data_dir.join("haseb.sqlite3"));
        let backup_dir = data_dir.join("backups");
        let log_dir = env_path("HASEB_LOG_DIR").unwrap_or_else(|| data_dir.join("logs"));
        let lock_path = data_dir.join(".haseb.lock");

        Ok(Self {
            data_dir,
            db_path,
            backup_dir,
            log_dir,
            lock_path,
        })
    }

    /// Create the directories with user-only permissions where supported.
    pub fn ensure_dirs(&self) -> AppResult<()> {
        for dir in [
            &self.data_dir,
            &self.backup_dir,
            &self.log_dir,
            self.db_path.parent().unwrap_or(&self.data_dir),
        ] {
            create_private_dir(dir)?;
        }
        Ok(())
    }
}

pub(crate) fn create_private_dir(path: &Path) -> AppResult<()> {
    let existed = path.exists();
    std::fs::create_dir_all(path).map_err(|e| {
        err_detail(
            "error.create_data_dir",
            format!("could not create {}: {e}", path.display()),
        )
    })?;
    #[cfg(unix)]
    if !existed {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Load `.env` in debug builds or when explicitly requested.
pub fn load_dotenv() {
    let load = cfg!(debug_assertions)
        || std::env::var("HASEB_LOAD_DOTENV")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
    if load {
        let _ = dotenvy::dotenv();
    }
}
