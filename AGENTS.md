## Skills
Project skills live in .opencode/skills/. Load them with the skill tool:
- smart-agent-workflow: use for every non-trivial task (plan, implement, verify, review diff).
- Read `docs/7aseb-documentation-entry-point.md` first in every new session, then follow its task-to-document routing table.
Always record new conventions and commands here, and decisions and remaining work in `docs/7aseb-design-decisions-known-issues-and-remaining-work.md`.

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

---

# Dioxus 0.7 — framework reference

These are general [Dioxus 0.7](https://dioxuslabs.com/learn/0.7) conventions. Dioxus 0.7 changes every API in Dioxus; `cx`, `Scope`, and `use_state` are gone. Use up-to-date documentation only. Provide concise code examples with detailed descriptions.

**Project scope (this repo):** `dioxus = { version = "0.7.1", features = ["router"] }`, `desktop = ["dioxus/desktop"]`; **desktop-only**. `main.rs` uses `dioxus::launch`; Cargo enables `dioxus/desktop`, **not** `web`, `server`, `webview`-only, or `fullstack`. This app does **not** use `dx serve`, web/server builds, server functions, or hydration, and `make web`/`make mobile` were removed. Run with `make desktop`; verify with `make verify`. The `dx serve`, `web`/`webview`/`server`, **Fullstack**, server-function, and **Hydration** sections below are **generic framework reference only**, not this project's configuration. The project rules above take precedence; do not infer `web`/`server`/`fullstack` usage from them.


# Dioxus Dependency

You can add Dioxus to your `Cargo.toml` like this:

```toml
[dependencies]
dioxus = { version = "0.7.1" }

[features]
default = ["web", "webview", "server"]
web = ["dioxus/web"]
webview = ["dioxus/desktop"]
server = ["dioxus/server"]
```

# Launching your application

You need to create a main function that sets up the Dioxus runtime and mounts your root component.

```rust
use dioxus::prelude::*;

fn main() {
	dioxus::launch(App);
}

#[component]
fn App() -> Element {
	rsx! { "Hello, Dioxus!" }
}
```

Then serve with `dx serve`:

```sh
curl -sSL http://dioxus.dev/install.sh | sh
dx serve
```

# UI with RSX

```rust
rsx! {
	div {
		class: "container", // Attribute
		color: "red", // Inline styles
		width: if condition { "100%" }, // Conditional attributes
		"Hello, Dioxus!"
	}
	// Prefer loops over iterators
	for i in 0..5 {
		div { "{i}" } // use elements or components directly in loops
	}
	if condition {
		div { "Condition is true!" } // use elements or components directly in conditionals
	}

	{children} // Expressions are wrapped in brace
	{(0..5).map(|i| rsx! { span { "Item {i}" } })} // Iterators must be wrapped in braces
}
```

# Assets

The asset macro can be used to link to local files to use in your project. All links start with `/` and are relative to the root of your project.

```rust
rsx! {
	img {
		src: asset!("/assets/image.png"),
		alt: "An image",
	}
}
```

## Styles

The `document::Stylesheet` component will inject the stylesheet into the `<head>` of the document

```rust
rsx! {
	document::Stylesheet {
		href: asset!("/assets/styles.css"),
	}
}
```

# Components

Components are the building blocks of apps

* Component are functions annotated with the `#[component]` macro.
* The function name must start with a capital letter or contain an underscore.
* A component re-renders only under two conditions:
	1.  Its props change (as determined by `PartialEq`).
	2.  An internal reactive state it depends on is updated.

```rust
#[component]
fn Input(mut value: Signal<String>) -> Element {
	rsx! {
		input {
            value,
			oninput: move |e| {
				*value.write() = e.value();
			},
			onkeydown: move |e| {
				if e.key() == Key::Enter {
					value.write().clear();
				}
			},
		}
	}
}
```

Each component accepts function arguments (props)

* Props must be owned values, not references. Use `String` and `Vec<T>` instead of `&str` or `&[T]`.
* Props must implement `PartialEq` and `Clone`.
* To make props reactive and copy, you can wrap the type in `ReadOnlySignal`. Any reactive state like memos and resources that read `ReadOnlySignal` props will automatically re-run when the prop changes.

# State

A signal is a wrapper around a value that automatically tracks where it's read and written. Changing a signal's value causes code that relies on the signal to rerun.

## Local State

The `use_signal` hook creates state that is local to a single component. You can call the signal like a function (e.g. `my_signal()`) to clone the value, or use `.read()` to get a reference. `.write()` gets a mutable reference to the value.

Use `use_memo` to create a memoized value that recalculates when its dependencies change. Memos are useful for expensive calculations that you don't want to repeat unnecessarily.

```rust
#[component]
fn Counter() -> Element {
	let mut count = use_signal(|| 0);
	let mut doubled = use_memo(move || count() * 2); // doubled will re-run when count changes because it reads the signal

	rsx! {
		h1 { "Count: {count}" } // Counter will re-render when count changes because it reads the signal
		h2 { "Doubled: {doubled}" }
		button {
			onclick: move |_| *count.write() += 1, // Writing to the signal rerenders Counter
			"Increment"
		}
		button {
			onclick: move |_| count.with_mut(|count| *count += 1), // use with_mut to mutate the signal
			"Increment with with_mut"
		}
	}
}
```

## Context API

The Context API allows you to share state down the component tree. A parent provides the state using `use_context_provider`, and any child can access it with `use_context`

```rust
#[component]
fn App() -> Element {
	let mut theme = use_signal(|| "light".to_string());
	use_context_provider(|| theme); // Provide a type to children
	rsx! { Child {} }
}

#[component]
fn Child() -> Element {
	let theme = use_context::<Signal<String>>(); // Consume the same type
	rsx! {
		div {
			"Current theme: {theme}"
		}
	}
}
```

# Async

For state that depends on an asynchronous operation (like a network request), Dioxus provides a hook called `use_resource`. This hook manages the lifecycle of the async task and provides the result to your component.

* The `use_resource` hook takes an `async` closure. It re-runs this closure whenever any signals it depends on (reads) are updated
* The `Resource` object returned can be in several states when read:
1. `None` if the resource is still loading
2. `Some(value)` if the resource has successfully loaded

```rust
let mut dog = use_resource(move || async move {
	// api request
});

match dog() {
	Some(dog_info) => rsx! { Dog { dog_info } },
	None => rsx! { "Loading..." },
}
```

# Routing

All possible routes are defined in a single Rust `enum` that derives `Routable`. Each variant represents a route and is annotated with `#[route("/path")]`. Dynamic Segments can capture parts of the URL path as parameters by using `:name` in the route string. These become fields in the enum variant.

The `Router<Route> {}` component is the entry point that manages rendering the correct component for the current URL.

You can use the `#[layout(NavBar)]` to create a layout shared between pages and place an `Outlet<Route> {}` inside your layout component. The child routes will be rendered in the outlet.

```rust
#[derive(Routable, Clone, PartialEq)]
enum Route {
	#[layout(NavBar)] // This will use NavBar as the layout for all routes
		#[route("/")]
		Home {},
		#[route("/blog/:id")] // Dynamic segment
		BlogPost { id: i32 },
}

#[component]
fn NavBar() -> Element {
	rsx! {
		a { href: "/", "Home" }
		Outlet<Route> {} // Renders Home or BlogPost
	}
}

#[component]
fn App() -> Element {
	rsx! { Router::<Route> {} }
}
```

```toml
dioxus = { version = "0.7.1", features = ["router"] }
```

# Fullstack

Fullstack enables server rendering and ipc calls. It uses Cargo features (`server` and a client feature like `web`) to split the code into a server and client binaries.

```toml
dioxus = { version = "0.7.1", features = ["fullstack"] }
```

## Server Functions

Use the `#[post]` / `#[get]` macros to define an `async` function that will only run on the server. On the server, this macro generates an API endpoint. On the client, it generates a function that makes an HTTP request to that endpoint.

```rust
#[post("/api/double/:path/&query")]
async fn double_server(number: i32, path: String, query: i32) -> Result<i32, ServerFnError> {
	tokio::time::sleep(std::time::Duration::from_secs(1)).await;
	Ok(number * 2)
}
```

## Hydration

Hydration is the process of making a server-rendered HTML page interactive on the client. The server sends the initial HTML, and then the client-side runs, attaches event listeners, and takes control of future rendering.

### Errors
The initial UI rendered by the component on the client must be identical to the UI rendered on the server.

* Use the `use_server_future` hook instead of `use_resource`. It runs the future on the server, serializes the result, and sends it to the client, ensuring the client has the data immediately for its first render.
* Any code that relies on browser-specific APIs (like accessing `localStorage`) must be run *after* hydration. Place this code inside a `use_effect` hook.
