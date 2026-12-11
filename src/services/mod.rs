pub mod auth;
pub mod backup;
pub mod catalog;
pub mod checkout;
pub mod debts;
pub mod inventory;
pub mod password;
pub mod purchases;
pub mod reports;
pub mod returns;
pub mod seed;
pub mod settings;
pub mod shifts;
pub mod stock_authorization;
pub mod treasury;
pub mod users;

use std::sync::{Arc, Mutex, OnceLock};

use crate::data::audit as audit_repo;
use crate::data::db::Db;
use crate::data::stock::LedgerMismatch;
use crate::domain::errors::{err_detail, AppError, AppResult};
use crate::domain::settings::Settings;
use crate::platform::clock::{detect_clock_anomaly, detect_session_clock_jump, now_ms};
use crate::platform::paths::{load_dotenv, Paths};
use crate::platform::single_instance::InstanceLock;
use crate::platform::{logging, logging::LogGuard};
use crate::services::password::{decode_pepper, PasswordHasher};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct StartupInfo {
    pub has_users: bool,
    pub role_review_pending: bool,
    pub treasury_initialized: bool,
    pub settings: Settings,
    pub clock_anomaly: Option<String>,
    pub ledger_mismatches: Vec<LedgerMismatch>,
}

/// All long-lived application handles.
pub struct Services {
    pub db: Db,
    pub paths: Paths,
    pub hasher: Arc<PasswordHasher>,
    pub startup: StartupInfo,
    _lock: Arc<InstanceLock>,
    _log: Arc<Mutex<Option<LogGuard>>>,
}

impl Clone for Services {
    fn clone(&self) -> Self {
        Self {
            db: self.db.clone(),
            paths: self.paths.clone(),
            hasher: self.hasher.clone(),
            startup: StartupInfo {
                has_users: self.startup.has_users,
                role_review_pending: self.startup.role_review_pending,
                treasury_initialized: self.startup.treasury_initialized,
                settings: self.startup.settings.clone(),
                clock_anomaly: self.startup.clock_anomaly.clone(),
                ledger_mismatches: self.startup.ledger_mismatches.clone(),
            },
            _lock: self._lock.clone(),
            _log: self._log.clone(),
        }
    }
}

static GLOBAL: OnceLock<Services> = OnceLock::new();

pub fn services() -> &'static Services {
    GLOBAL.get().expect("services initialized before launch")
}

pub fn init_global() -> AppResult<&'static Services> {
    let services = Services::init()?;
    GLOBAL
        .set(services)
        .map_err(|_| AppError::new("error.already_initialized"))?;
    Ok(GLOBAL.get().expect("just set"))
}

impl Services {
    /// Full startup sequence from section 4.5 of the build brief.
    pub fn init() -> AppResult<Self> {
        load_dotenv();
        let paths = Paths::resolve()?;
        paths.ensure_dirs()?;
        let lock = InstanceLock::acquire(&paths.lock_path)?;

        let log = match logging::init(&paths.log_dir) {
            Ok(guard) => Some(guard),
            Err(error) => {
                eprintln!("logging unavailable: {error}");
                None
            }
        };

        tracing::info!(
            version = APP_VERSION,
            os = std::env::consts::OS,
            db = %paths.db_path.display(),
            "starting 7aseb"
        );

        let db = Db::open(&paths.db_path, &paths.backup_dir)?;
        let _settings = settings::ensure_default_backup_dir(&db, &paths.backup_dir)?;
        // Migrations have run in Db::open, so it is safe to write the audit
        // row for a restore whose marker was left before the last exit.
        backup::flush_pending_restore_audit(&db, &paths)?;

        let hasher = Arc::new(build_hasher(&db)?);

        let now = now_ms();
        // Anchor the steady clock at startup so jumps are noticed from the
        // first UI tick rather than after the first auto-lock poll.
        let _ = detect_session_clock_jump(now);
        if db.meta_get("installed_at")?.is_none() {
            db.meta_set("installed_at", &now.to_string())?;
        }
        db.meta_set("app_version", APP_VERSION)?;
        db.meta_set("schema_version", &db.schema_version()?)?;

        let last_seen = db
            .meta_get("last_seen_at")?
            .and_then(|value| value.parse::<i64>().ok());
        let clock_anomaly = detect_clock_anomaly(last_seen, now);
        {
            let conn = db.lock()?;
            crate::data::db::touch_last_seen(&conn, now)?;
        }
        if let Some(anomaly) = &clock_anomaly {
            let conn = db.lock()?;
            audit_repo::log(
                &conn,
                None,
                "clock_anomaly",
                "system",
                None,
                Some(serde_json::json!({"detail": anomaly, "last_seen_at": last_seen})),
                None,
                now,
            )?;
            tracing::warn!(detail = %anomaly, "clock anomaly detected");
        }

        // close_stale writes `shift_auto_closed` audit rows inside its txn.
        let closed = db.txn(|tx| crate::data::shifts::close_stale(tx, now))?;
        if !closed.is_empty() {
            tracing::warn!(count = closed.len(), "closed stale shifts");
        }

        // AUD-12: read + audit `ledger_mismatch` in one transaction.
        let ledger_mismatches = db.txn(|tx| {
            let mismatches = crate::data::stock::ledger_mismatches(tx)?;
            for mismatch in &mismatches {
                audit_repo::log(
                    tx,
                    None,
                    "ledger_mismatch",
                    "product",
                    Some(&mismatch.product_id.to_string()),
                    Some(serde_json::json!({
                        "name": mismatch.product_name,
                        "cached_stock": mismatch.cached_stock,
                        "ledger_sum": mismatch.ledger_sum
                    })),
                    None,
                    now,
                )?;
            }
            Ok(mismatches)
        })?;

        let dev_seed = std::env::var("HASEB_DEV_SEED")
            .map(|value| value == "1" || value.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        if dev_seed && cfg!(debug_assertions) {
            seed::seed_dev(&db, &hasher)?;
        } else if dev_seed {
            tracing::warn!("HASEB_DEV_SEED ignored in release build");
        }

        // AUD-12: `settings::load` runs once.
        let settings = settings::load(&db)?;
        match backup::auto_daily(&db, &settings, &paths) {
            Ok(Some(path)) => tracing::info!(path = %path.display(), "daily backup created"),
            Ok(None) => {}
            Err(error) => tracing::warn!(error = %error.log_detail(), "daily backup failed"),
        }

        let has_users = {
            let conn = db.lock()?;
            crate::data::users::count_users(&conn)? > 0
        };
        let role_review_pending = users::role_review_pending(&db)?;
        let treasury_initialized = {
            let conn = db.lock()?;
            crate::data::treasury::initialized(&conn)?
        };

        tracing::info!(
            schema = %db.schema_version()?,
            users = has_users,
            pepper = hasher.pepper_enabled(),
            "startup complete"
        );

        Ok(Self {
            db,
            paths,
            hasher,
            startup: StartupInfo {
                has_users,
                role_review_pending,
                treasury_initialized,
                settings,
                clock_anomaly,
                ledger_mismatches,
            },
            _lock: Arc::new(lock),
            _log: Arc::new(Mutex::new(log)),
        })
    }

    pub fn settings(&self) -> AppResult<Settings> {
        settings::load(&self.db)
    }

    pub fn has_users(&self) -> AppResult<bool> {
        let conn = self.db.lock()?;
        Ok(crate::data::users::count_users(&conn)? > 0)
    }

    pub fn diagnostics(&self) -> AppResult<Diagnostics> {
        let conn = self.db.lock()?;
        let mismatches = crate::data::stock::ledger_mismatches(&conn)?;
        let integrity: String = conn
            .query_row("PRAGMA quick_check", [], |row| row.get(0))
            .map_err(AppError::from)?;
        let schema_version: String = conn
            .query_row(
                "SELECT COALESCE(MAX(version), '0') FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .map_err(AppError::from)?;
        let fts_ok = crate::data::db::ensure_fts5(&conn).is_ok();
        Ok(Diagnostics {
            app_version: APP_VERSION.to_string(),
            schema_version,
            db_path: self.paths.db_path.display().to_string(),
            data_dir: self.paths.data_dir.display().to_string(),
            backup_dir: self.paths.backup_dir.display().to_string(),
            integrity,
            fts_ok,
            pepper_enabled: self.hasher.pepper_enabled(),
            ledger_mismatches: mismatches,
            invariant_violations: crate::data::db::check_app_invariants(&conn)?,
            clock_anomaly: self.startup.clock_anomaly.clone(),
            has_users: crate::data::users::count_users(&conn)? > 0,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagnostics {
    pub app_version: String,
    pub schema_version: String,
    pub db_path: String,
    pub data_dir: String,
    pub backup_dir: String,
    pub integrity: String,
    pub fts_ok: bool,
    pub pepper_enabled: bool,
    pub ledger_mismatches: Vec<LedgerMismatch>,
    /// Cross-table invariant violations found on startup (see `data::db`).
    pub invariant_violations: Vec<String>,
    pub clock_anomaly: Option<String>,
    pub has_users: bool,
}

fn ensure_pepper_verifier(db: &Db, hasher: &PasswordHasher) -> AppResult<()> {
    if hasher.pepper_enabled() && db.meta_get("pepper_verifier")?.is_none() {
        let verifier = hasher.hash(crate::services::password::PEPPER_VERIFIER_TEXT)?;
        db.meta_set("pepper_verifier", &verifier)?;
    }
    Ok(())
}

fn build_hasher(db: &Db) -> AppResult<PasswordHasher> {
    let env_pepper = std::env::var("HASEB_PASSWORD_PEPPER")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let marker = db.meta_get("password_pepper_enabled")?;

    match marker.as_deref() {
        None => {
            // AUD-12: a restored DB missing `app_meta.password_pepper_enabled`
            // must not silently rebind peppered hashing onto un-peppered
            // existing password hashes. Only a fresh (empty-`users`) DB may
            // adopt `HASEB_PASSWORD_PEPPER`.
            let has_existing_users = {
                let conn = db.lock()?;
                crate::data::users::count_users(&conn)? > 0
            };
            if env_pepper.is_some() && has_existing_users {
                tracing::warn!(
                    "HASEB_PASSWORD_PEPPER is set but this database has no pepper marker and existing users; not rebinding to peppered hashing"
                );
                db.meta_set("password_pepper_enabled", "0")?;
                Ok(PasswordHasher::new(None))
            } else {
                let pepper = match &env_pepper {
                    Some(value) => decode_pepper(value)?,
                    None => None,
                };
                let enabled = if pepper.is_some() { "1" } else { "0" };
                db.meta_set("password_pepper_enabled", enabled)?;
                let hasher = PasswordHasher::new(pepper);
                ensure_pepper_verifier(db, &hasher)?;
                Ok(hasher)
            }
        }
        Some("1") => {
            let Some(value) = &env_pepper else {
                return Err(err_detail(
                    "error.pepper_missing",
                    "password_pepper_enabled=1 but HASEB_PASSWORD_PEPPER is empty",
                ));
            };
            let pepper = decode_pepper(value)?
                .ok_or_else(|| err_detail("error.pepper_missing", "pepper could not be decoded"))?;
            let hasher = PasswordHasher::new(Some(pepper));
            ensure_pepper_verifier(db, &hasher)?;
            Ok(hasher)
        }
        Some(_) => {
            if env_pepper.is_some() {
                tracing::warn!(
                    "HASEB_PASSWORD_PEPPER is set but this database was created without a pepper; ignoring it"
                );
            }
            Ok(PasswordHasher::new(None))
        }
    }
}

#[cfg(test)]
mod integration_tests;
