.PHONY: desktop build release bundle check fmt fmt-check test clippy verify clean install help reset-db db-reset reset_database resetdb reset-backups reset-backup reset_backups reset_backup resetbackups backups-reset reset-all reset_all

.DEFAULT_GOAL := help

help: ## Show available commands
	@grep -E '^[a-zA-Z_-]+:.*?## ' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  make %-10s %s\n", $$1, $$2}'

install: ## Install the Dioxus CLI
	cargo install dioxus-cli --version 0.7.10 --locked

desktop: ## Run the desktop app with hot reload
	dx serve --platform desktop

build: ## Debug build (desktop)
	dx build --platform desktop

release: ## Optimized build (desktop)
	dx build --release --platform desktop

bundle: ## Package the app for distribution
	dx bundle --release --platform desktop

check: ## Type-check all targets
	cargo check --all-targets

fmt: ## Format Rust code and rsx! blocks
	cargo fmt
	dx fmt

fmt-check: ## Check Rust formatting without changing files
	cargo fmt --all -- --check

test: ## Run all tests
	cargo test --all-targets

clippy: ## Lint all targets with warnings denied
	cargo clippy -q --all-targets -- -D warnings

verify: fmt-check clippy test ## Run the complete stable-state quality gate

clean: ## Remove build artifacts
	cargo clean
	rm -rf dist

db-reset reset_database resetdb: reset-db

reset-db: ## Fully reset the local database (delete DB file and sidecars)
	@set -euo pipefail; \
	expand_home() { case "$$1" in \~) printf '%s\n' "$$HOME" ;; \~/*) printf '%s/%s\n' "$$HOME" "$$(printf '%s' "$$1" | sed 's|^~/||')" ;; *) printf '%s\n' "$$1" ;; esac; }; \
	if [ -f .env ]; then echo "note: reset targets do not load .env; export overrides explicitly." >&2; fi; \
	if pgrep -xi haseb >/dev/null 2>&1 || pgrep -xi 7aseb >/dev/null 2>&1; then \
	  echo "7aseb is running; stop it before resetting the database." >&2; exit 1; \
	fi; \
	if [ -n "$${HASEB_DATA_DIR:-}" ]; then DATA_DIR="$${HASEB_DATA_DIR}"; else \
	  case "$$(uname -s)" in \
	    Darwin) DATA_DIR="$$HOME/Library/Application Support/7aseb" ;; \
	    Linux) DATA_DIR="$$HOME/.local/share/7aseb" ;; \
	    MINGW*|MSYS*|CYGWIN*) DATA_DIR="$${APPDATA:-$$HOME/AppData/Roaming}/7aseb" ;; \
	    *) DATA_DIR="$$HOME/.local/share/7aseb" ;; \
	  esac; \
	fi; \
	DATA_DIR="$$(expand_home "$$DATA_DIR")"; \
	if [ -n "$${HASEB_DB_PATH:-}" ]; then DB_PATH="$$(expand_home "$${HASEB_DB_PATH}")"; else DB_PATH="$$DATA_DIR/haseb.sqlite3"; fi; \
	for f in "$$DB_PATH" "$$DB_PATH-wal" "$$DB_PATH-shm" "$$DB_PATH-journal"; do \
	  if [ -e "$$f" ]; then rm -f -- "$$f"; echo "removed $$f"; fi; \
	done; \
	rm -f -- "$$DATA_DIR/.haseb.lock"; \
	rm -f -- "$$DATA_DIR"/backups/pending-restore-*.json; \
	echo "Database reset. The app will recreate it on next launch."

reset-backup reset_backups reset_backup resetbackups backups-reset: reset-backups

reset-backups: ## Remove backup files, safety copies, pre-migration backups, and restore markers
	@set -euo pipefail; \
	expand_home() { case "$$1" in \~) printf '%s\n' "$$HOME" ;; \~/*) printf '%s/%s\n' "$$HOME" "$$(printf '%s' "$$1" | sed 's|^~/||')" ;; *) printf '%s\n' "$$1" ;; esac; }; \
	if [ -f .env ]; then echo "note: reset targets do not load .env; export overrides explicitly." >&2; fi; \
	if pgrep -xi haseb >/dev/null 2>&1 || pgrep -xi 7aseb >/dev/null 2>&1; then \
	  echo "7aseb is running; stop it before resetting backups." >&2; exit 1; \
	fi; \
	if [ -n "$${HASEB_DATA_DIR:-}" ]; then DATA_DIR="$${HASEB_DATA_DIR}"; else \
	  case "$$(uname -s)" in \
	    Darwin) DATA_DIR="$$HOME/Library/Application Support/7aseb" ;; \
	    Linux) DATA_DIR="$$HOME/.local/share/7aseb" ;; \
	    MINGW*|MSYS*|CYGWIN*) DATA_DIR="$${APPDATA:-$$HOME/AppData/Roaming}/7aseb" ;; \
	    *) DATA_DIR="$$HOME/.local/share/7aseb" ;; \
	  esac; \
	fi; \
	DATA_DIR="$$(expand_home "$$DATA_DIR")"; \
	if [ -n "$${HASEB_DB_PATH:-}" ]; then DB_PATH="$$(expand_home "$${HASEB_DB_PATH}")"; else DB_PATH="$$DATA_DIR/haseb.sqlite3"; fi; \
	clean_backups_dir() { \
	  dir="$$1"; \
	  if [ -n "$$dir" ] && [ -d "$$dir" ]; then \
	    find "$$dir" -maxdepth 1 -type f \( -name 'haseb-*.sqlite3' -o -name 'safety-*.sqlite3' -o -name 'pre-migration-*.sqlite3' -o -name 'pending-restore-*.json' -o -name '*.sqlite3-wal' -o -name '*.sqlite3-shm' -o -name '*.sqlite3-journal' \) -delete; \
	    echo "cleaned $$dir"; \
	  fi; \
	}; \
	clean_backups_dir "$$DATA_DIR/backups"; \
	if [ -f "$$DB_PATH" ] && command -v python3 >/dev/null 2>&1; then \
	  CUSTOM="$$(python3 -c 'import sqlite3,sys; con=sqlite3.connect(sys.argv[1]); r=con.execute("SELECT value FROM settings WHERE key=?",("backup_dir",)).fetchone(); print((r[0] if r and r[0] else ""))' "$$DB_PATH" 2>/dev/null || true)"; \
	  if [ -n "$$CUSTOM" ]; then clean_backups_dir "$$(expand_home "$$CUSTOM")"; fi; \
	fi; \
	rm -f -- "$$DATA_DIR"/pending-restore-*.json; \
	echo "Backups reset."

reset-all: reset-backups reset-db ## Reset backups and the database together
reset_all: reset-all
