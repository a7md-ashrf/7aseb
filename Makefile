.PHONY: run web mobile build release bundle check fmt clippy clean install help

.DEFAULT_GOAL := help

help: ## Show available commands
	@grep -E '^[a-zA-Z_-]+:.*?## ' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  make %-10s %s\n", $$1, $$2}'

install: ## Install the Dioxus CLI
	cargo install dioxus-cli

clean:
	rm -rf target

desktop: ## Run the desktop app with hot reload
	dx serve --platform desktop

web: ## Run the web app with hot reload
	dx serve --platform web

mobile: ## Run on the iOS simulator
	dx serve --platform ios

build: ## Debug build (desktop)
	dx build --platform desktop

release: ## Optimized build (desktop)
	dx build --release --platform desktop

bundle: ## Package the app for distribution
	dx bundle --release --platform desktop

check: ## Type-check without building
	cargo check

fmt: ## Format Rust code and rsx! blocks
	cargo fmt
	dx fmt

clippy: ## Lint
	cargo clippy -- -D warnings

clean: ## Remove build artifacts
	cargo clean
	rm -rf dist