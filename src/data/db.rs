use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::domain::errors::{err_detail, AppError, AppResult};
use crate::platform::clock::now_ms;

const MIGRATIONS: &[(&str, &str)] = &[
    ("0001_init", include_str!("migrations/0001_init.sql")),
    (
        "0002_seed_settings",
        include_str!("migrations/0002_seed_settings.sql"),
    ),
    (
        "0003_hardening_triggers",
        include_str!("migrations/0003_hardening_triggers.sql"),
    ),
    (
        "0004_drop_product_unit",
        include_str!("migrations/0004_drop_product_unit.sql"),
    ),
    (
        "0005_cleanup_and_invariants",
        include_str!("migrations/0005_cleanup_and_invariants.sql"),
    ),
    (
        "0006_schema_invariants",
        include_str!("migrations/0006_schema_invariants.sql"),
    ),
    (
        "0007_rbac_stock_and_receivables",
        include_str!("migrations/0007_rbac_stock_and_receivables.sql"),
    ),
    (
        "0008_return_disposition_and_hardening",
        include_str!("migrations/0008_return_disposition_and_hardening.sql"),
    ),
    (
        "0009_versatile_stock_keys_and_category_delete",
        include_str!("migrations/0009_versatile_stock_keys_and_category_delete.sql"),
    ),
    (
        "0010_unified_treasury_and_purchases",
        include_str!("migrations/0010_unified_treasury_and_purchases.sql"),
    ),
    (
        "0011_stock_key_usage_limits",
        include_str!("migrations/0011_stock_key_usage_limits.sql"),
    ),
    (
        "0012_single_treasury_balance",
        include_str!("migrations/0012_single_treasury_balance.sql"),
    ),
    (
        "0013_stock_key_usage_guard",
        include_str!("migrations/0013_stock_key_usage_guard.sql"),
    ),
    (
        "0014_drop_treasury_projection",
        include_str!("migrations/0014_drop_treasury_projection.sql"),
    ),
    (
        "0015_sale_offer_discounts",
        include_str!("migrations/0015_sale_offer_discounts.sql"),
    ),
];

/// Thread-safe handle to the single local SQLite connection.
#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    path: PathBuf,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db").field("path", &self.path).finish()
    }
}

impl Db {
    pub fn open(path: &Path, pre_migration_backup_dir: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                err_detail(
                    "error.create_data_dir",
                    format!("could not create {}: {e}", parent.display()),
                )
            })?;
        }
        let conn = Connection::open(path).map_err(|e| {
            err_detail(
                "error.database_open",
                format!("could not open {}: {e}", path.display()),
            )
        })?;
        prepare_connection(&conn)?;
        ensure_fts5(&conn)?;

        let has_existing_schema = table_exists(&conn, "users")?;
        if has_existing_schema {
            let pending = pending_migrations(&conn)?;
            if !pending.is_empty() {
                create_pre_migration_backup(&conn, pre_migration_backup_dir)?;
            }
        }

        migrate(&conn)?;
        quick_check(&conn)?;
        for issue in check_app_invariants(&conn)? {
            tracing::warn!(issue = %issue, "application invariant violation");
        }

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path: path.to_path_buf(),
        })
    }

    /// In-memory database used by tests.
    #[cfg(test)]
    pub fn open_in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory().map_err(AppError::from)?;
        prepare_connection(&conn)?;
        ensure_fts5(&conn)?;
        migrate(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path: PathBuf::from(":memory:"),
        })
    }

    pub fn lock(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| AppError::new("error.database_busy"))
    }

    /// Run a closure inside a single transaction. The closure must not panic.
    pub fn txn<T>(&self, f: impl FnOnce(&Transaction<'_>) -> AppResult<T>) -> AppResult<T> {
        let mut guard = self.lock()?;
        // All writers acquire the write lock up front: read-then-write sequences
        // inside a transaction cannot race once another process is involved.
        let tx = guard
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(AppError::from)?;
        let value = f(&tx)?;
        tx.commit().map_err(AppError::from)?;
        Ok(value)
    }

    pub fn meta_get(&self, key: &str) -> AppResult<Option<String>> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT value FROM app_meta WHERE key = ?1")
            .map_err(AppError::from)?;
        let mut rows = stmt.query([key]).map_err(AppError::from)?;
        match rows.next().map_err(AppError::from)? {
            Some(row) => Ok(Some(row.get(0).map_err(AppError::from)?)),
            None => Ok(None),
        }
    }

    pub fn meta_set(&self, key: &str, value: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO app_meta(key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )
        .map_err(AppError::from)?;
        Ok(())
    }

    pub fn schema_version(&self) -> AppResult<String> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT COALESCE(MAX(version), '0') FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .map_err(AppError::from)
    }

    /// Copy the live database into `destination` using the SQLite backup API.
    pub fn backup_to(&self, destination: &Path) -> AppResult<()> {
        if let Some(parent) = destination.parent() {
            crate::platform::paths::create_private_dir(parent)?;
        }
        let source = self.lock()?;
        let mut target = Connection::open(destination).map_err(AppError::from)?;
        // Backups contain password hashes and all sales data; never leave a
        // user-chosen backup folder's files readable by other local users.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(destination, std::fs::Permissions::from_mode(0o600));
        }
        {
            let backup = Backup::new(&source, &mut target).map_err(AppError::from)?;
            backup
                .run_to_completion(50, Duration::from_millis(20), None)
                .map_err(AppError::from)?;
        }
        target
            .execute_batch("PRAGMA journal_mode=DELETE;")
            .map_err(AppError::from)?;
        Ok(())
    }
}

/// Monotonically advance the `last_seen_at` activity marker. Never moves it
/// backwards, so a rolled-back system clock cannot erase recorded activity.
pub fn touch_last_seen(conn: &Connection, now: i64) -> AppResult<()> {
    conn.execute(
        "INSERT INTO app_meta(key, value) VALUES ('last_seen_at', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value
         WHERE CAST(app_meta.value AS INTEGER) < CAST(excluded.value AS INTEGER)",
        [now],
    )
    .map_err(AppError::from)?;
    Ok(())
}

fn prepare_connection(conn: &Connection) -> AppResult<()> {
    conn.busy_timeout(Duration::from_millis(5_000))
        .map_err(AppError::from)?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA synchronous = FULL;",
    )
    .map_err(AppError::from)?;
    // WAL is unsupported for :memory: databases; ignore that specific failure.
    let _ = conn.pragma_update(None, "journal_mode", "WAL");
    Ok(())
}

pub fn ensure_fts5(conn: &Connection) -> AppResult<()> {
    let probe = conn.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS temp.fts5_probe USING fts5(x);
         DROP TABLE IF EXISTS temp.fts5_probe;",
    );
    probe.map_err(|e| {
        err_detail(
            "error.fts5_missing",
            format!("SQLite build does not provide FTS5: {e}"),
        )
    })
}

fn table_exists(conn: &Connection, table: &str) -> AppResult<bool> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
            [table],
            |row| row.get(0),
        )
        .map_err(AppError::from)?;
    Ok(count > 0)
}

fn applied_schema_versions(conn: &Connection) -> AppResult<HashSet<String>> {
    let mut stmt = conn
        .prepare("SELECT version FROM schema_migrations")
        .map_err(AppError::from)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(AppError::from)?;
    let mut applied = HashSet::new();
    for row in rows {
        applied.insert(row.map_err(AppError::from)?);
    }
    Ok(applied)
}

fn ensure_supported_schema_versions(applied: &HashSet<String>) -> AppResult<()> {
    if let Some(unknown) = applied
        .iter()
        .find(|version| !MIGRATIONS.iter().any(|(known, _)| known == version))
    {
        return Err(err_detail(
            "error.schema_unsupported",
            format!("unsupported schema migration {unknown}"),
        ));
    }
    // Applied versions must be a prefix of `MIGRATIONS`. A gap (or an empty
    // table alongside existing tables) would make `migrate` re-apply a
    // migration to an already-migrated schema after a restore.
    let expected: HashSet<&str> = MIGRATIONS
        .iter()
        .take(applied.len())
        .map(|(version, _)| *version)
        .collect();
    if applied.len() != expected.len()
        || applied
            .iter()
            .any(|version| !expected.contains(version.as_str()))
    {
        return Err(err_detail(
            "error.schema_unsupported",
            "non-contiguous schema migrations",
        ));
    }
    Ok(())
}

/// AUD-04: an empty `schema_migrations` table alongside an existing schema
/// (e.g. `users`) would make `migrate` re-apply `0001_init.sql`. Reject it.
fn reject_empty_applied_on_existing_schema(
    conn: &Connection,
    applied: &HashSet<String>,
) -> AppResult<()> {
    if applied.is_empty() && table_exists(conn, "users")? {
        return Err(err_detail(
            "error.schema_unsupported",
            "empty schema_migrations on existing schema",
        ));
    }
    Ok(())
}

fn pending_migrations(conn: &Connection) -> AppResult<Vec<&'static str>> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version TEXT PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )
    .map_err(AppError::from)?;
    let applied = applied_schema_versions(conn)?;
    ensure_supported_schema_versions(&applied)?;
    reject_empty_applied_on_existing_schema(conn, &applied)?;
    Ok(MIGRATIONS
        .iter()
        .filter(|(version, _)| !applied.contains(*version))
        .map(|(version, _)| *version)
        .collect())
}

fn migrate(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version TEXT PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )
    .map_err(AppError::from)?;

    let applied = applied_schema_versions(conn)?;
    ensure_supported_schema_versions(&applied)?;
    reject_empty_applied_on_existing_schema(conn, &applied)?;

    for (version, sql) in MIGRATIONS {
        if applied.contains(*version) {
            continue;
        }
        let rebuilds_foreign_keys = *version == "0007_rbac_stock_and_receivables";
        if rebuilds_foreign_keys {
            // SQLite ignores this pragma while a transaction is active.
            conn.execute_batch("PRAGMA foreign_keys=OFF;")
                .map_err(AppError::from)?;
        }
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(AppError::from)?;
        let result = (|| -> AppResult<()> {
            conn.execute_batch(sql).map_err(AppError::from)?;
            conn.execute(
                "INSERT INTO schema_migrations(version, applied_at) VALUES (?1, ?2)",
                rusqlite::params![version, now_ms()],
            )
            .map_err(AppError::from)?;
            if rebuilds_foreign_keys {
                let violation: Option<String> = conn
                    .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
                    .optional()
                    .map_err(AppError::from)?;
                if let Some(table) = violation {
                    return Err(err_detail(
                        "error.database",
                        format!("foreign key violation after {version}: {table}"),
                    ));
                }
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                conn.execute_batch("COMMIT;").map_err(AppError::from)?;
                if rebuilds_foreign_keys {
                    conn.execute_batch("PRAGMA foreign_keys=ON;")
                        .map_err(AppError::from)?;
                }
                tracing::info!(migration = version, "applied migration");
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                if rebuilds_foreign_keys {
                    let _ = conn.execute_batch("PRAGMA foreign_keys=ON;");
                }
                return Err(e);
            }
        }
    }
    Ok(())
}

/// Cross-table invariants that SQLite cannot express with a simple CHECK.
/// Returns human-readable violation summaries instead of failing startup: a
/// restored/legacy database may contain old inconsistencies that should be
/// surfaced and repaired, not made invisible.
pub fn check_app_invariants(conn: &Connection) -> AppResult<Vec<String>> {
    let checks: [(&str, &str); 21] = [
        (
            "refund_exceeds_sale_line",
            "SELECT COUNT(*) FROM sale_items
             WHERE refunded_quantity > quantity OR refunded_amount_minor > final_amount_minor",
        ),
        // AUD/schema: refunded_* must match SUM(return_items).
        (
            "refunded_quantity_mismatch",
            "SELECT COUNT(*) FROM sale_items si WHERE si.refunded_quantity <>
             COALESCE((SELECT SUM(quantity) FROM return_items ri WHERE ri.sale_item_id = si.id), 0)",
        ),
        (
            "refunded_amount_mismatch",
            "SELECT COUNT(*) FROM sale_items si WHERE si.refunded_amount_minor <>
             COALESCE((SELECT SUM(refund_amount_minor) FROM return_items ri WHERE ri.sale_item_id = si.id), 0)",
        ),
        // closed shifts need an end time at/after start
        (
            "closed_shift_without_end",
            "SELECT COUNT(*) FROM shifts WHERE is_open = 0 AND ended_at IS NULL",
        ),
        (
            "shift_end_before_start",
            "SELECT COUNT(*) FROM shifts WHERE ended_at IS NOT NULL AND ended_at < started_at",
        ),
        (
            "return_total_mismatch",
            "SELECT COUNT(*) FROM returns r WHERE r.total_minor <>
             COALESCE((SELECT SUM(refund_amount_minor) FROM return_items ri WHERE ri.return_id = r.id), 0)",
        ),
        (
            "sale_offer_allocation_mismatch",
            "SELECT COUNT(*) FROM sales s WHERE s.offer_discount_minor <>
             COALESCE((SELECT SUM(offer_allocated_minor) FROM sale_items si
                       WHERE si.sale_id = s.id), 0)",
        ),
        (
            "sale_total_mismatch",
            "SELECT COUNT(*) FROM sales s WHERE s.total_minor <>
             COALESCE((SELECT SUM(final_amount_minor) FROM sale_items si WHERE si.sale_id = s.id), 0)
             - s.offer_discount_minor",
        ),
        (
            "open_shift_with_end_time",
            "SELECT COUNT(*) FROM shifts WHERE is_open = 1 AND ended_at IS NOT NULL",
        ),
        (
            "invalid_receipt_sequence",
            "SELECT COUNT(*) FROM receipt_counters WHERE next_sequence < 1",
        ),
        (
            "credit_sale_without_debt",
            "SELECT COUNT(*) FROM sales s WHERE s.payment_method = 'credit'
             AND NOT EXISTS (SELECT 1 FROM debts d WHERE d.sale_id = s.id)",
        ),
        (
            "noncredit_sale_with_debt",
            "SELECT COUNT(*) FROM sales s WHERE s.payment_method <> 'credit'
             AND EXISTS (SELECT 1 FROM debts d WHERE d.sale_id = s.id)",
        ),
        (
            "debt_charge_mismatch",
            "SELECT COUNT(*) FROM debts d WHERE
             (SELECT COALESCE(SUM(amount_minor), 0) FROM debt_ledger_entries e
              WHERE e.debt_id = d.id AND e.entry_type = 'charge') <> d.principal_minor",
        ),
        (
            "debt_cached_balance_mismatch",
            "SELECT COUNT(*) FROM debts d WHERE d.outstanding_minor <>
             COALESCE((SELECT e.balance_after_minor FROM debt_ledger_entries e
                       WHERE e.debt_id = d.id ORDER BY e.id DESC LIMIT 1), -1)",
        ),
        (
            "debt_entry_balance_invalid",
            "SELECT COUNT(*) FROM debt_ledger_entries e JOIN debts d ON d.id = e.debt_id
             WHERE e.balance_after_minor < 0 OR e.balance_after_minor > d.principal_minor",
        ),
        (
            "sub_egp_money_amount",
            "SELECT COUNT(*) FROM (
               SELECT id FROM products WHERE price_minor % 100 <> 0
                 OR COALESCE(discount_price_minor, 0) % 100 <> 0 OR cost_minor % 100 <> 0
               UNION ALL SELECT id FROM sales WHERE subtotal_minor % 100 <> 0
                 OR discount_total_minor % 100 <> 0 OR tax_total_minor % 100 <> 0
                 OR total_minor % 100 <> 0 OR COALESCE(cash_received_minor, 0) % 100 <> 0
                 OR COALESCE(change_minor, 0) % 100 <> 0
               UNION ALL SELECT id FROM sale_items WHERE unit_price_minor % 100 <> 0
                 OR discount_minor % 100 <> 0 OR tax_minor % 100 <> 0
                 OR final_amount_minor % 100 <> 0 OR cost_snapshot_minor % 100 <> 0
                 OR refunded_amount_minor % 100 <> 0
               UNION ALL SELECT id FROM shifts WHERE opening_float_minor % 100 <> 0
                 OR COALESCE(counted_cash_minor, 0) % 100 <> 0
                 OR COALESCE(expected_cash_minor, 0) % 100 <> 0
                 OR COALESCE(variance_minor, 0) % 100 <> 0
               UNION ALL SELECT id FROM returns WHERE total_minor % 100 <> 0
               UNION ALL SELECT id FROM debts WHERE principal_minor % 100 <> 0
                 OR initial_payment_minor % 100 <> 0 OR initial_outstanding_minor % 100 <> 0
                 OR outstanding_minor % 100 <> 0
               UNION ALL SELECT id FROM debt_ledger_entries WHERE amount_minor % 100 <> 0
                 OR balance_after_minor % 100 <> 0 OR COALESCE(cash_received_minor, 0) % 100 <> 0
                 OR COALESCE(change_minor, 0) % 100 <> 0
               UNION ALL SELECT id FROM return_settlements WHERE amount_minor % 100 <> 0
             )",
        ),
        (
            "tax_rate_not_whole_percent",
            "SELECT COUNT(*) FROM settings
             WHERE key = 'tax_rate_bps' AND CAST(value AS INTEGER) % 100 <> 0",
        ),
        (
            "return_settlement_total_mismatch",
            "SELECT COUNT(*) FROM returns r WHERE r.total_minor <>
             COALESCE((SELECT SUM(rs.amount_minor) FROM return_settlements rs
                       WHERE rs.return_id = r.id), 0)",
        ),
        (
            "purchase_payment_mismatch",
            "SELECT COUNT(*) FROM stock_purchases p WHERE p.total_cost_minor <>
             COALESCE((SELECT SUM(pp.amount_minor) FROM stock_purchase_payments pp
                       WHERE pp.purchase_id = p.id), 0)",
        ),
        (
            "purchase_line_total_mismatch",
            "SELECT COUNT(*) FROM stock_purchases p WHERE p.total_cost_minor <>
             COALESCE((SELECT SUM(pl.total_cost_minor) FROM stock_purchase_lines pl
                       WHERE pl.purchase_id = p.id), 0)",
        ),
        (
            "stock_key_usage_mismatch",
            "SELECT COUNT(*) FROM stock_authorization_keys k WHERE k.used_count <>
             COALESCE((SELECT COUNT(DISTINCT u.use_batch) FROM stock_key_usage_lines u
                       WHERE u.key_id = k.id), 0)",
        ),
    ];
    let mut issues = Vec::new();
    for (name, sql) in checks {
        let count: i64 = conn
            .query_row(sql, [], |row| row.get(0))
            .map_err(AppError::from)?;
        if count > 0 {
            issues.push(format!("{name}: {count}"));
        }
    }
    Ok(issues)
}

fn quick_check(conn: &Connection) -> AppResult<()> {
    let result: String = conn
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(AppError::from)?;
    if result.eq_ignore_ascii_case("ok") {
        Ok(())
    } else {
        Err(err_detail("error.database_corrupt", result))
    }
}

fn create_pre_migration_backup(conn: &Connection, dir: &Path) -> AppResult<()> {
    std::fs::create_dir_all(dir)?;
    // AUD-12: millisecond timestamp avoids 1-second collisions.
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%.3f");
    let dest = dir.join(format!("pre-migration-{stamp}.sqlite3"));
    let mut target = Connection::open(&dest).map_err(AppError::from)?;
    {
        let backup = Backup::new(conn, &mut target).map_err(AppError::from)?;
        backup
            .run_to_completion(50, Duration::from_millis(20), None)
            .map_err(AppError::from)?;
    }
    // Backups contain password hashes; never leave readable by other local users.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o600));
    }
    tracing::info!(path = %dest.display(), "created pre-migration backup");
    Ok(())
}

/// Validate a candidate backup without modifying it.
pub fn validate_backup_file(path: &Path) -> AppResult<()> {
    if !path.exists() {
        return Err(AppError::new("error.backup_not_found"));
    }
    let conn = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| err_detail("error.backup_invalid", e.to_string()))?;
    let check: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .map_err(|e| err_detail("error.backup_invalid", e.to_string()))?;
    if !check.eq_ignore_ascii_case("ok") {
        return Err(err_detail("error.backup_invalid", check));
    }
    let mut violations = conn
        .prepare("PRAGMA foreign_key_check")
        .map_err(|e| err_detail("error.backup_invalid", e.to_string()))?;
    let rows = violations
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| err_detail("error.backup_invalid", e.to_string()))?;
    if let Some(first) = rows.map_while(Result::ok).next() {
        return Err(err_detail(
            "error.backup_invalid",
            format!("foreign key violation in {first}"),
        ));
    }
    let applied = applied_schema_versions(&conn)?;
    // AUD-04: reject empty `schema_migrations` alongside existing tables.
    if applied.is_empty() {
        return Err(err_detail(
            "error.schema_unsupported",
            "empty schema_migrations on existing schema",
        ));
    }
    ensure_supported_schema_versions(&applied)?;
    let mut required_tables = vec![
        "users",
        "admin_recovery_codes",
        "shifts",
        "auth_events",
        "categories",
        "products",
        "product_images",
        "sales",
        "sale_items",
        "returns",
        "return_items",
        "stock_movements",
        "settings",
        "audit_events",
        "receipt_counters",
        "app_meta",
        "login_throttle",
        "schema_migrations",
        "product_fts",
    ];
    if applied.contains("0007_rbac_stock_and_receivables") {
        required_tables.extend([
            "product_identity_sequence",
            "product_tombstones",
            "stock_authorization_keys",
            "debt_customers",
            "debts",
            "debt_ledger_entries",
            "return_settlements",
        ]);
    }
    if applied.contains("0009_versatile_stock_keys_and_category_delete") {
        required_tables.push("stock_key_usage_lines");
    }
    if applied.contains("0010_unified_treasury_and_purchases") {
        required_tables.extend([
            "treasury_ledger_entries",
            "stock_purchases",
            "stock_purchase_lines",
            "stock_purchase_payments",
        ]);
        if applied.contains("0012_single_treasury_balance")
            && !applied.contains("0014_drop_treasury_projection")
        {
            required_tables.push("treasury_balance");
        } else if !applied.contains("0012_single_treasury_balance") {
            required_tables.push("treasury_accounts");
        }
    }
    if applied.contains("0007_rbac_stock_and_receivables") {
        let user_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
            .map_err(AppError::from)?;
        let admin_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM users WHERE is_active = 1 AND role = 'admin'",
                [],
                |row| row.get(0),
            )
            .map_err(AppError::from)?;
        if user_count > 0 && admin_count == 0 {
            return Err(err_detail(
                "error.no_active_admin",
                "backup contains users but no active administrator",
            ));
        }
    }
    for table in required_tables {
        if !table_exists(&conn, table)? {
            return Err(err_detail(
                "error.backup_invalid",
                format!("missing table {table}"),
            ));
        }
    }
    Ok(())
}

/// Copy a validated backup into the live database and report success.
pub fn restore_backup(db: &Db, backup_path: &Path) -> AppResult<()> {
    validate_backup_file(backup_path)?;
    let source = Connection::open_with_flags(
        backup_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| err_detail("error.backup_invalid", e.to_string()))?;
    let mut live = db.lock()?;
    {
        let backup = Backup::new(&source, &mut live).map_err(AppError::from)?;
        backup
            .run_to_completion(50, Duration::from_millis(20), None)
            .map_err(AppError::from)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> Db {
        Db::open_in_memory().expect("db")
    }

    #[test]
    fn migrates_and_seeds() {
        let db = test_db();
        let guard = db.lock().unwrap();
        let count: i64 = guard
            .query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))
            .unwrap();
        assert!(count >= 23);
        let dead: i64 = guard
            .query_row(
                "SELECT COUNT(*) FROM settings WHERE key IN (
                    'allow_cashier_returns', 'refund_admin_threshold_minor',
                    'manager_override_enabled', 'require_receipt_for_cashier_return',
                    'business_day_mode')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dead, 0);
        let fts: i64 = guard
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='product_fts'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fts, 1);
    }

    #[test]
    fn populated_pre_receivables_database_migrates_without_losing_history() {
        let conn = Connection::open_in_memory().unwrap();
        prepare_connection(&conn).unwrap();
        for (version, sql) in MIGRATIONS.iter().take(6) {
            conn.execute_batch(sql)
                .unwrap_or_else(|error| panic!("{version}: {error}"));
        }
        conn.execute_batch(
            "INSERT INTO users(username, display_name, password_hash, role, created_at, updated_at)
                 VALUES ('u', 'User', 'hash', 'admin', 1, 1);
             INSERT INTO shifts(user_id, started_at, is_open, opening_float_minor)
                 VALUES (1, 1, 1, 0);
             INSERT INTO categories(name, normalized_name, created_at, updated_at)
                 VALUES ('Cat', 'cat', 1, 1);
             INSERT INTO products(sku, name, category_id, price_minor, stock_qty, created_at, updated_at)
                 VALUES ('P1', 'Product', 1, 100, 5, 1, 1);
             INSERT INTO product_images(product_id, mime_type, bytes, width, height, updated_at)
                 VALUES (1, 'image/jpeg', X'00', 1, 1, 1);
             INSERT INTO sales(receipt_no, shift_id, cashier_id, subtotal_minor,
                 discount_total_minor, tax_total_minor, total_minor, payment_method, status,
                 return_window_days, tax_rate_bps, tax_inclusive, created_at)
                 VALUES ('INV-1', 1, 1, 100, 0, 0, 100, 'cash', 'completed', 3, 0, 1, 1);
             INSERT INTO sale_items(sale_id, product_id, name_snapshot, sku_snapshot,
                 unit_snapshot, unit_price_minor, discount_minor, quantity, tax_minor,
                 final_amount_minor, cost_snapshot_minor)
                 VALUES (1, 1, 'Product', 'P1', '', 100, 0, 1, 0, 100, 50);
             INSERT INTO returns(return_no, sale_id, shift_id, processed_by, reason,
                 total_minor, payment_method, created_at)
                 VALUES ('RET-1', 1, 1, 1, 'reason', 100, 'cash', 1);
             INSERT INTO return_items(return_id, sale_item_id, quantity, refund_amount_minor)
                 VALUES (1, 1, 1, 100);
             INSERT INTO stock_movements(product_id, delta, balance_after, movement_type,
                 actor_id, created_at)
                 VALUES (1, 5, 5, 'initial', 1, 1);",
        )
        .unwrap();

        conn.execute_batch("PRAGMA foreign_keys=OFF;").unwrap();
        conn.execute_batch(MIGRATIONS[6].1).unwrap();
        let fk_violations = {
            let mut stmt = conn.prepare("PRAGMA foreign_key_check").unwrap();
            stmt.query_map([], |_| Ok(()))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
                .len()
        };
        assert_eq!(fk_violations, 0);
        conn.execute_batch(MIGRATIONS[7].1).unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON;").unwrap();

        let item: (i64, Option<i64>, i64) = conn
            .query_row(
                "SELECT original_product_id, product_id, final_amount_minor FROM sale_items",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(item, (1, Some(1), 100));
        let movement: (String, String, Option<i64>) = conn
            .query_row(
                "SELECT product_name_snapshot, product_sku_snapshot, product_id FROM stock_movements",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(movement, ("Product".to_string(), "P1".to_string(), Some(1)));
        let settlement: (String, i64) = conn
            .query_row(
                "SELECT kind, amount_minor FROM return_settlements",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(settlement, ("cash".to_string(), 100));
        assert!(conn
            .execute("DELETE FROM products WHERE id = 1", [])
            .is_err());
    }

    #[test]
    fn backup_and_startup_reject_unknown_schema_and_validate_all_core_tables() {
        let db = test_db();
        let dir = PathBuf::from("target");
        let path = dir.join(format!("schema-validation-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        db.backup_to(&path).unwrap();
        validate_backup_file(&path).unwrap();

        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations(version, applied_at) VALUES ('9999_future', 1)",
                [],
            )
            .unwrap();
        }
        assert_eq!(
            validate_backup_file(&path).unwrap_err().key,
            "error.schema_unsupported"
        );
        assert_eq!(
            Db::open(&path, &dir).unwrap_err().key,
            "error.schema_unsupported"
        );

        {
            let conn = Connection::open(&path).unwrap();
            conn.execute(
                "DELETE FROM schema_migrations WHERE version = '9999_future'",
                [],
            )
            .unwrap();
            conn.execute("DROP TABLE product_fts", []).unwrap();
        }
        assert_eq!(
            validate_backup_file(&path).unwrap_err().key,
            "error.backup_invalid"
        );
        let _ = std::fs::remove_file(&path);
    }

    // AUD-04: empty schema_migrations alongside existing tables is rejected.
    #[test]
    fn backup_rejects_empty_schema_migrations() {
        let db = test_db();
        let dir = PathBuf::from("target");
        let path = dir.join(format!(
            "schema-empty-migrations-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        db.backup_to(&path).unwrap();
        validate_backup_file(&path).unwrap();
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute("DELETE FROM schema_migrations", []).unwrap();
        }
        assert_eq!(
            validate_backup_file(&path).unwrap_err().key,
            "error.schema_unsupported"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn cleanup_migration_guards_invariants() {
        let db = test_db();
        let conn = db.lock().unwrap();
        let now = now_ms();

        let columns: Vec<String> = conn
            .prepare("PRAGMA table_info(users)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert!(!columns.iter().any(|name| name == "failed_login_count"));
        assert!(!columns.iter().any(|name| name == "locked_until"));

        conn.execute(
            "INSERT INTO users(username, display_name, password_hash, role, created_at, updated_at)
             VALUES ('u', 'U', 'h', 'admin', ?1, ?1)",
            [now],
        )
        .unwrap();
        assert!(conn
            .execute(
                "INSERT INTO products(sku, name, price_minor, created_at, updated_at)
                 VALUES ('', 'Bad', 100, ?1, ?1)",
                [now],
            )
            .is_err());
        conn.execute(
            "INSERT INTO products(sku, name, price_minor, created_at, updated_at)
             VALUES ('P1', 'Test', 100, ?1, ?1)",
            [now],
        )
        .unwrap();

        assert!(conn
            .execute(
                "INSERT INTO shifts(user_id, started_at, is_open, opening_float_minor)
                 VALUES (1, ?1, 1, -1)",
                [now],
            )
            .is_err());
        conn.execute(
            "INSERT INTO shifts(user_id, started_at, is_open, opening_float_minor)
             VALUES (1, ?1, 1, 0)",
            [now],
        )
        .unwrap();

        conn.execute(
            "INSERT INTO sales(receipt_no, shift_id, cashier_id, subtotal_minor,
                discount_total_minor, tax_total_minor, total_minor, payment_method,
                status, return_window_days, tax_rate_bps, tax_inclusive, created_at)
             VALUES ('R1', 1, 1, 100, 0, 0, 100, 'cash', 'completed', 3, 0, 1, ?1)",
            [now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO sale_items(sale_id, original_product_id, product_id, name_snapshot, sku_snapshot,
                unit_snapshot, unit_price_minor, discount_minor, quantity, tax_minor,
                final_amount_minor, cost_snapshot_minor)
             VALUES (1, 1, 1, 'Test', 'P1', '', 100, 0, 2, 0, 100, 0)",
            [],
        )
        .unwrap();
        assert!(conn
            .execute(
                "UPDATE sale_items SET refunded_quantity = 3 WHERE id = 1",
                []
            )
            .is_err());
        assert!(conn
            .execute(
                "UPDATE sale_items SET refunded_quantity = 1, refunded_amount_minor = 101
                 WHERE id = 1",
                []
            )
            .is_err());

        conn.execute(
            "INSERT INTO categories(name, normalized_name, created_at, updated_at)
             VALUES ('A', 'a', ?1, ?1)",
            [now],
        )
        .unwrap();
        assert!(conn
            .execute(
                "INSERT INTO categories(name, normalized_name, created_at, updated_at)
                 VALUES ('a', 'a', ?1, ?1)",
                [now],
            )
            .is_err());

        assert!(check_app_invariants(&conn).unwrap().is_empty());
    }

    #[test]
    fn stock_movements_are_append_only() {
        let db = test_db();
        let guard = db.lock().unwrap();
        let now = now_ms();
        guard
            .execute(
                "INSERT INTO users(username, display_name, password_hash, role, created_at, updated_at)
                 VALUES ('admin', 'Admin', 'hash', 'admin', ?1, ?1)",
                [now],
            )
            .unwrap();
        guard
            .execute(
                "INSERT INTO products(sku, name, price_minor, created_at, updated_at)
                 VALUES ('P1', 'Test', 100, ?1, ?1)",
                [now],
            )
            .unwrap();
        guard
            .execute(
                "INSERT INTO stock_movements(original_product_id, product_id, product_name_snapshot,
                    product_sku_snapshot, delta, balance_after, movement_type, actor_id, created_at)
                 VALUES (1, 1, 'Test', 'P1', 5, 5, 'initial', 1, ?1)",
                [now],
            )
            .unwrap();
        assert!(guard
            .execute("UPDATE stock_movements SET delta = 10 WHERE id = 1", [])
            .is_err());
        assert!(guard
            .execute("DELETE FROM stock_movements WHERE id = 1", [])
            .is_err());
    }
}
