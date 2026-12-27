# 7aseb (حاسب)

Arabic-first, offline desktop point-of-sale application built with Dioxus 0.7 and SQLite. It includes product and stock management, cash/card/credit sales, customer receivables and installments, returns with per-line stock disposition, shifts, receipts, reports, users, backups, and audit history.

Accounts have one of two roles. Admins manage users, catalog, settings, backups, diagnostics, and manual stock changes. Cashiers sell, process in-window returns, view reports, and may add stock only with a usage-limited authorization key issued by an admin; one use can record a multi-line stock-in. A unified POS treasury tracks one pooled balance; restocks are paid from that pool or marked as external cash. Late returns require an admin. Money is displayed and entered in whole Egyptian pounds.

## Prerequisites

- Stable Rust toolchain
- Dioxus CLI 0.7.x (`cargo install dioxus-cli --locked`)
- A C compiler for bundled SQLite
- Platform requirements for Dioxus Desktop:
  - macOS: Xcode Command Line Tools
  - Windows: MSVC Build Tools and WebView2
  - Linux: GTK/WebKitGTK development packages

## Configure

```bash
cp .env.example .env
```

`.env` is local-only and must never be committed. Development loads it automatically; release builds use OS environment variables unless `HASEB_LOAD_DOTENV=1` is explicitly set.

Useful overrides:

- `HASEB_DATA_DIR`: application data directory
- `HASEB_DB_PATH`: exact SQLite path (takes precedence over `HASEB_DATA_DIR`)
- `HASEB_DEV_SEED=true`: seed demo data in debug builds only; keep disabled for real use
- `HASEB_PASSWORD_PEPPER`: optional base64 Argon2 pepper

If a pepper is enabled, back it up separately. Losing or changing it makes existing passwords unverifiable. Database backups do not contain `.env` or the pepper.

## Run and verify

```bash
make desktop       # development with hot reload
make verify        # formatting, all-target clippy, and all tests
make release       # optimized desktop build
make bundle        # distributable desktop package
make reset-db       # delete the local database and sidecars; recreated on next launch
make reset-backups  # remove backup files, safety copies, pre-migration backups, restore markers
```

The equivalent individual checks are:

```bash
cargo fmt --all -- --check
cargo clippy -q --all-targets -- -D warnings
cargo test --all-targets
```

On a fresh database, the app asks for the first username, display name, and password. There are no default production credentials. Only one shift can be open per installation.

## Data and recovery

By default, application data is stored in the OS application-data directory:

- macOS: `~/Library/Application Support/7aseb`
- Windows: `%APPDATA%\7aseb`
- Linux: `~/.local/share/7aseb`

The database, product images, logs, lock file, and default backups live there. Choose an external backup folder in Settings for protection against disk failure. Restoring a backup requires an application restart so migrations and startup integrity checks run against the restored database.

## License

This project is source-available under the [7aseb Source-Available Commercial Use License 1.0](LICENSE).

- You may use it for your own business, including multiple branches and employees of the same legal entity.
- You may make private modifications for your own permitted use.
- You may create and host a Fork only if it clearly identifies its owner and is presented as an unofficial fork.
- You may not sell the Software or any Fork, or offer a Fork as a hosted/managed service to third parties.
- Forks and modified versions are the sole responsibility of their owners; the original author provides no warranty or liability for them.

## Architectural limits

This is a desktop-only, single-device, local SQLite application with no server or cloud sync. SQLite file access is not a hard security boundary, data is not encrypted at rest, card refunds are completed manually on the card terminal, and in-memory carts/held sales are lost on a crash. Sales, returns, stock movements, and audit history are protected as append-only records by application transactions and SQLite triggers.
