## Skills
Project skills live in .opencode/skills/. Load them with the skill tool:
- smart-agent-workflow: use for every non-trivial task (plan, implement, verify, review diff).
- token-economy: use on every task; search before reading, filter command output, keep replies short.
- desktop-ui-testing: use whenever views/components change or a UI bug is reported.
Always record new conventions and commands here, and decisions and remaining work in TASKS.md.

## Verification & Gotchas
- The crate-wide `#![allow(dead_code, unused, unreachable_code)]` was REMOVED (ML-21). Gate: `cargo clippy -q --all-targets -- -D warnings` must stay clean. Use `make verify` for the complete formatting + clippy + all-target test gate. The `--force-warn dead_code --force-warn unused` audit additionally surfaces macro artifacts (component "unused import" warnings, rsx brace lints) that plain clippy suppresses — ignore those, fix real items.
- `src/routes.rs` has a narrow module-level `#![allow(unreachable_code)]` for the dioxus-router `Routable` derive artifact only; do not widen it.
- For `VirtualDom` component render tests (Rung 3), use `AppState::new_for_test(settings, has_users)` via `use_context_provider` and assert on `dioxus_ssr::render(&dom)` (dev-dependency). Never call `AppState::new()` in tests (panics on uninitialized `GLOBAL`).
- Dioxus event handlers that diverge (e.g. `std::process::exit`) need an explicit `-> ()` return annotation or `SpawnIfAsync` fails.
- Live DB lives at `~/Library/Application Support/7aseb/haseb.sqlite3` (override: `HASEB_DATA_DIR`/`HASEB_DB_PATH`). Deleting the data dir = factory first launch (admin registration). Check `pgrep -fl 7aseb` before touching it.
- `restore_backup` does NOT re-run migrations on the restored DB; `AppState.restart_required` and the root `RestartGate` therefore replace every route with a force-exit modal. Do not move this state back into `BackupsPage` (clearing the session would unmount it).
- Backup/startup schema validation rejects unknown migration versions. When adding a migration, update `MIGRATIONS`; when adding a required core table, also update `validate_backup_file`'s table list.
- Full logical, loophole, conflict, and empirical test audit is documented in `docs/MissLogical.md` (all ML-01–ML-24 implemented; see `docs/TASKS.md` §13).
- Single-user-type refactoring (removing roles/admin/cashier distinctions and giving all active users full capabilities via `require_active_user`) is implemented and documented in `docs/RemoveRolesImplementationGuide.md` (see `docs/TASKS.md` §14).
- **Icons:** never use emoji, text glyphs, or inline `<svg>` in UI code. Use the offline Lucide set: SVGs live in `assets/icons/`, and the reusable `Icon { name, size, color, class }` component (`src/components/icon.rs`, re-exported from `ui.rs`) embeds them via `include_str!`. To add one, drop the SVG in `assets/icons/` and add a `raw_svg` match arm. Window/app icon is `assets/7-logo.png` (see `docs/TASKS.md` §16).
