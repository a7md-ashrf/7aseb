## Skills
Project skills live in .opencode/skills/. Load them with the skill tool:
- smart-agent-workflow: use for every non-trivial task (plan, implement, verify, review diff).
- token-economy: use on every task; search before reading, filter command output, keep replies short.
Always record new conventions and commands here, and decisions and remaining work in TASKS.md.

## Verification & Gotchas
- **Numeric aggregation:** SQLite `SUM(a*b)` silently clamps on overflow; `sales::{net_totals,profit_range}` + `products::valuation` aggregate i64 in Rust `i128` checked → `error.numeric_overflow`. SQLite `integer overflow` maps to `error.numeric_overflow` in `AppError::from`. Schema trigger aborts map to stable `error.*` keys.
- **Checkout:** `checkout::checkout(actor, db, request)` reads authoritative `Settings` inside `db.txn`; do not pass `&Settings`. `receipt_prefix` rejects `RET`/non-`[A-Za-z0-9_]`. `settings::load` once per startup.
- **Migration `0006_schema_invariants`:** trigger-only invariants; update `MIGRATIONS`. Empty `schema_migrations` on existing schema rejected (`error.schema_unsupported`).
- The crate-wide `#![allow(dead_code, unused, unreachable_code)]` was REMOVED (ML-21). Gate: `cargo clippy -q --all-targets -- -D warnings` must stay clean. Use `make verify` for the complete formatting + clippy + all-target test gate. The `--force-warn dead_code --force-warn unused` audit additionally surfaces macro artifacts (component "unused import" warnings, rsx brace lints) that plain clippy suppresses — ignore those, fix real items.
- `src/routes.rs` has a narrow module-level `#![allow(unreachable_code)]` for the dioxus-router `Routable` derive artifact only; do not widen it.
- For `VirtualDom` component render tests (Rung 3), use `AppState::new_for_test(settings, has_users)` via `use_context_provider` and assert on `dioxus_ssr::render(&dom)` (dev-dependency). Never call `AppState::new()` in tests (panics on uninitialized `GLOBAL`).
- Dioxus event handlers that diverge (e.g. `std::process::exit`) need an explicit `-> ()` return annotation or `SpawnIfAsync` fails.
- **Auth UI:** always call `PasswordHasher::{hash,verify}` inside `tokio::task::spawn_blocking` from event handlers (pattern: `views/shell.rs` `unlock`); clone signal values to owned strings before `spawn` so handlers stay `FnMut`.
- **Toasts:** construct them only via `AppState::{ok,fail,fail_error}`; `Toast.id` is a monotonic generation used by the auto-dismiss effect, so identical consecutive messages each get their own TTL.
- **Clock:** `detect_clock_anomaly` (startup, backward-only via `last_seen_at`) and `detect_session_clock_jump` (running session, wall vs steady clock) are audit-only; throttles use wall time. Auto-lock idle math must stay saturating.
- **Backups:** custom backup dirs/files are chmod'ed `0700`/`0600` on Unix; `backup_restored` is recorded via a `pending-restore-*.json` marker in the default data dir, flushed by `Services::init` after migrations — do not log it directly in `backup::restore`.
- **Reset helpers:** `make reset-db` deletes the resolved DB (honoring `HASEB_DATA_DIR`/`HASEB_DB_PATH`) plus sidecars/lock/pending markers; `make reset-backups` removes backup artifacts in the default and DB-configured custom backup dirs. Both refuse to run while `haseb` is running.
- **Sell page:** keyboard navigation and Enter must both resolve items through `views/sell.rs::resolve_sale_items`; never let arrow keys read the async `results()` resource while Enter resolves synchronously.
- Live DB lives at `~/Library/Application Support/7aseb/haseb.sqlite3` (override: `HASEB_DATA_DIR`/`HASEB_DB_PATH`). Deleting the data dir = factory first launch (admin registration). Check `pgrep -fl 7aseb` before touching it.
- `restore_backup` does NOT re-run migrations on the restored DB; `AppState.restart_required` and the root `RestartGate` therefore replace every route with a force-exit modal. Do not move this state back into `BackupsPage` (clearing the session would unmount it).
- Backup/startup schema validation rejects unknown **and non-contiguous** migration versions, and runs `PRAGMA foreign_key_check`. When adding a migration, update `MIGRATIONS`; when adding a required core table, also update `validate_backup_file`'s table list.
- Full logical/conflict audit (`docs/MissLogical-Audit-Review-2026-11-30.md`, `MLR-*`, ML-01–ML-24) has been applied; remediation history in `docs/TASKS.md`. The audit `.md` files were removed from disk and `/docs` is excluded from the remote repo.
- Single-user-type refactoring (removing roles/admin/cashier distinctions and giving all active users full capabilities via `require_active_user`) is implemented; `users.role` is kept in SQLite solely for old-backup compatibility.
- **Icons:** never use emoji, text glyphs, or inline `<svg>` in UI code. Use the offline Lucide set: SVGs live in `assets/icons/`, and the reusable `Icon { name, size, color, class }` component (`src/components/icon.rs`, re-exported from `ui.rs`) embeds them via `include_str!`. To add one, drop the SVG in `assets/icons/` and add a `raw_svg` match arm. Window/app icon is `assets/7-logo.png` (see `docs/TASKS.md` §16).
