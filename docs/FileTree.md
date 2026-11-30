# File Tree

Current source tree (verified 2026-11-30; `.env`, `TASKS.md`, `target/` and runtime data are
local-only / gitignored).

```
7aseb/
├── .env                         # local-only overrides (gitignored)
├── .env.example
├── .gitignore
├── AGENTS.md
├── Cargo.lock
├── Cargo.toml
├── Dioxus.toml
├── Makefile
├── README.md
├── clippy.toml
├── tailwind.css
├── assets/
│   ├── 7-logo.png
│   ├── icons/                   # offline Lucide SVGs used by components::Icon
│   └── styling/
│       ├── main.css
│       ├── receipt.css
│       └── theme.css
├── docs/                        # now tracked (see .gitignore)
│   ├── AGENTS.md
│   ├── FileTree.md
│   ├── FunctionalitiesAndDataFlow.md
│   ├── MissLogical-Audit-Review-2026-11-30.md   # full logical audit + decisions
│   ├── RemoveRolesImplementationGuide.md
│   └── TASKS.md
├── src/
│   ├── app.rs                   # AppState (signals, session, cart, toasts)
│   ├── main.rs                  # services init, desktop launch
│   ├── routes.rs                # Routable enum + route components
│   ├── components/
│   │   ├── icon.rs              # Icon { name, size, color, class } (embedded SVGs)
│   │   ├── mod.rs
│   │   ├── nav.rs
│   │   ├── receipt.rs
│   │   └── ui.rs
│   ├── data/
│   │   ├── audit.rs
│   │   ├── categories.rs
│   │   ├── db.rs                # connection, migrations, backup validation/restore, invariants
│   │   ├── mod.rs
│   │   ├── products.rs
│   │   ├── receipts.rs
│   │   ├── returns.rs
│   │   ├── sales.rs
│   │   ├── settings.rs
│   │   ├── shifts.rs
│   │   ├── stock.rs
│   │   ├── users.rs
│   │   └── migrations/
│   │       ├── 0001_init.sql
│   │       ├── 0002_seed_settings.sql
│   │       ├── 0003_hardening_triggers.sql
│   │       ├── 0004_drop_product_unit.sql
│   │       └── 0005_cleanup_and_invariants.sql
│   ├── domain/
│   │   ├── errors.rs
│   │   ├── mod.rs
│   │   ├── money.rs
│   │   ├── product.rs
│   │   ├── returns.rs
│   │   ├── sale.rs
│   │   ├── settings.rs
│   │   ├── shift.rs
│   │   ├── text.rs
│   │   └── user.rs
│   ├── i18n/mod.rs              # ar/en strings
│   ├── platform/
│   │   ├── clock.rs
│   │   ├── images.rs
│   │   ├── logging.rs
│   │   ├── mod.rs
│   │   ├── paths.rs
│   │   ├── print.rs
│   │   └── single_instance.rs
│   ├── services/
│   │   ├── auth.rs              # login, throttles, recovery, shifts, credentials
│   │   ├── backup.rs
│   │   ├── catalog.rs
│   │   ├── checkout.rs
│   │   ├── integration_tests.rs
│   │   ├── inventory.rs
│   │   ├── mod.rs               # Services/StartupInfo/Diagnostics
│   │   ├── password.rs
│   │   ├── reports.rs
│   │   ├── returns.rs
│   │   ├── seed.rs
│   │   ├── settings.rs
│   │   ├── shifts.rs
│   │   └── users.rs
│   └── views/
│       ├── account.rs  audit.rs  auth.rs  backups.rs  categories.rs
│       ├── dashboard.rs  diagnostics.rs  inventory.rs  mod.rs
│       ├── products.rs  reports.rs  returns.rs  sales.rs  sell.rs
│       └── settings.rs  shell.rs  shift.rs  users.rs
```

Notes:
- `docs/MissLogical.md` is referenced in historical docs; it no longer exists. The current audit
  is `docs/MissLogical-Audit-Review-2026-11-30.md` (with the decisions taken on 2026-11-30).
- `services/approvals.rs` and `src/utils/` were removed with the single-user-type refactoring.
- Product `unit` was removed by `0004`; `sale_items.unit_snapshot` is kept for old receipts only.
