## Skills
Project skills live in .agents/skills/ (`npx skills add` installs project-scope skills there and OpenCode loads that directory). Load them with the skill tool:
- smart-agent-workflow: use for every non-trivial task (plan, implement, verify, review diff).
- guard skills (clean-code-guard, test-guard, docs-guard): installed from `amElnagdy/guard-skills` under `.agents/skills/`; run them as review passes on code, test, and docs diffs.
- teach: installed from `mattpocock/skills` under `.agents/skills/teach`; user-invoked teaching workspace (MISSION.md, lessons/, reference/, learning-records/).
- Source code is authoritative. `/docs` is local-only and Git-ignored; after documenting a source review, run `python3 docs/check-documentation-freshness.py` without `--refresh` until source and document have been reviewed together.
Always record new conventions, commands, decisions, and remaining work here.

## Verification & Gotchas
- **Numeric aggregation:** SQLite `SUM(a*b)` can clamp/promote on overflow; `sales::{net_totals,profit_range}` + `products::valuation` aggregate i64 values in Rust `i128` with checked intermediate arithmetic and checked final `i128` → `i64` narrowing. SQLite `integer overflow` maps to `error.numeric_overflow` in `AppError::from`; schema trigger aborts map to stable `error.*` keys.
- **Checkout:** `checkout::checkout(actor, db, request)` reads authoritative `Settings` inside `db.txn`; do not pass `&Settings`. `receipt_prefix` rejects `RET`/non-`[A-Za-z0-9_]` during settings updates, but loaded legacy/restored values are not revalidated. `settings::load` once per startup.
- **Migration `0006_schema_invariants`:** trigger-only invariants; update `MIGRATIONS`. Empty `schema_migrations` on existing schema rejected (`error.schema_unsupported`).
- **Migrations `0007_rbac_stock_and_receivables` / `0008_return_disposition_and_hardening`:** `0007` rebuilds `sales`, `returns`, `sale_items`, and `stock_movements`; the runner disables foreign keys before that transaction and requires `PRAGMA foreign_key_check` before commit. Preserve IDs, snapshots, counters, indexes, and final trigger semantics when editing. `0007` adds RBAC guards, stock-authorization keys, product tombstones/identity sequence, debt customers/ledgers, and return settlements. `0008` adds per-line return disposition, customer merge aliases, and append-only guards for users, products, debts, and stock keys. `0009` makes stock keys versatile (multi-line usage table), drops the category delete guard, and preserves used legacy keys while revoking unused product-specific ones. Never edit an applied migration; append a new one.
- **Money:** SQLite `_minor` columns remain piastres, but every user-entered/displayed amount is whole EGP. `parse_amount` rejects decimals and multiplies EGP by 100; `format_minor` renders whole EGP. Tax is calculated at invoice level and allocated to lines by largest remainder, so line tax stays whole EGP. Tax-rate entry and backup sizes are also whole numbers. New financial code must not introduce sub-pound tender.
- **Returns:** `return_items.disposition` is `sellable` (restocks), `damaged`, or `write_off` (both refund without re-entering sellable stock). Keep the refund, sale-item counters, and settlement ledger atomic; never silently restock a non-sellable disposition.
- The crate-wide `#![allow(dead_code, unused, unreachable_code)]` was REMOVED (ML-21). Gate: `cargo clippy -q --all-targets -- -D warnings` must stay clean. Use `make verify` for the complete formatting + clippy + all-target test gate. The `--force-warn dead_code --force-warn unused` audit additionally surfaces macro artifacts (component "unused import" warnings, rsx brace lints) that plain clippy suppresses — ignore those, fix real items.
- `src/routes.rs` has a narrow module-level `#![allow(unreachable_code)]` for the dioxus-router `Routable` derive artifact only; do not widen it.
- For `VirtualDom` component render tests (Rung 3), use `AppState::new_for_test(settings, has_users)` via `use_context_provider` and assert on `dioxus_ssr::render(&dom)` (dev-dependency). Never call `AppState::new()` in tests (panics on uninitialized `GLOBAL`).
- Dioxus event handlers that diverge (e.g. `std::process::exit`) need an explicit `-> ()` return annotation or `SpawnIfAsync` fails.
- **Auth UI:** always call `PasswordHasher::{hash,verify}` inside `tokio::task::spawn_blocking` from event handlers (pattern: `views/shell.rs` `unlock`); clone signal values to owned strings before `spawn` so handlers stay `FnMut`.
- **Toasts:** construct them only via `AppState::{ok,fail,fail_error}`; `Toast.id` is a monotonic generation used by the auto-dismiss effect, so identical consecutive messages each get their own TTL.
- **Clock:** `detect_clock_anomaly` (startup, backward-only via `last_seen_at`) and `detect_session_clock_jump` (running session, wall vs steady clock) are audit-only; throttles use wall time. Auto-lock idle math must stay saturating. Local report days resolve the first representable instant of each calendar date, so midnight DST gaps and 23/25-hour days are handled.
- **Backups:** custom backup dirs/files are chmod'ed `0700`/`0600` on Unix, with best-effort error handling; `backup_restored` is recorded via a `pending-restore-*.json` marker in the default data dir, flushed by `Services::init` after migrations. Markers are retained until audit delivery succeeds. A `pepper_verifier` in `app_meta` lets restore reject a wrong-but-decodable pepper. Safety/pre-migration copies still share the ordinary retention pool, so preserve them deliberately.
- **Reset helpers:** `make reset-db` and `make reset-backups` honor process-environment `HASEB_DATA_DIR`/`HASEB_DB_PATH` but do not load `.env`; process-check/delete is not atomic with the app lock. Directory lists are newline-separated, so paths containing spaces are preserved.
- **Sell page:** keyboard navigation and Enter must both resolve items through `views/sell.rs::resolve_sale_items`; never let arrow keys read the async `results()` resource while Enter resolves synchronously.
- Live DB lives at `~/Library/Application Support/7aseb/haseb.sqlite3` (override: `HASEB_DATA_DIR`/`HASEB_DB_PATH`). Deleting the data dir = factory first launch (admin registration). Check `pgrep -fl 7aseb` before touching it.
- `restore_backup` does NOT re-run migrations on the restored DB; `AppState.restart_required` and the root `RestartGate` therefore replace every route with a force-exit modal. Do not move this state back into `BackupsPage` (clearing the session would unmount it).
- Backup and startup migration checks reject unknown **and non-contiguous** versions. Backup validation runs `PRAGMA foreign_key_check`; live startup runs `quick_check` plus custom invariant queries, not an explicit FK check. Required-table checks are migration-version-aware so older contiguous backups remain restorable. When adding a migration, update `MIGRATIONS`; when adding a required core table, add it to `validate_backup_file` under the appropriate applied version.
- **RBAC:** `users.role` is authoritative; never trust the session copy for a privileged mutation. Use `services::users::{require_admin,require_role}` with the live connection inside `db.txn`, not a pre-transaction check. Preserve at least one active admin (service guard plus the `users_last_active_admin_*` triggers), forbid self role changes, and keep `/users`, `/settings`, `/backups`, and `/diagnostics` admin-gated in both routes and services. `/audit` is read-only for both roles; its mutations are not exposed. A legacy `rbac_role_review_pending` metadata flag forces a one-time admin review; cashiers must be told to ask an admin.
- **Stock authorization:** keys are stored only as Argon2 hashes with a public selector and a `max_uses`/`used_count` limit. One use is one multi-line positive stock-in; there is no product or quantity cap. Verify the cashier, remaining uses, expiry, revocation, and owned open shift; require every product to be active; write all stock movements, purchase rows, and `stock_key_usage_lines` grouped by `use_batch`; consume one use conditionally; and audit in one transaction. Never log or persist plaintext codes. Admin manual stock operations remain separate from key consumption.
- **Product/category deletion:** product deletion is guarded by a tombstone and zero cached stock, writes off remaining stock as a `deletion` movement, and preserves sale/stock snapshots. Category deletion is admin-only, requires reauthentication, and deletes every product in the category through that same guarded path before deleting the category; warn that deleted products cannot be returned.
- **Credit sales and receivables:** credit principal is a sale, not cash. `debts` is a projection of the append-only `debt_ledger_entries` (`charge`, `payment`, `return_reduction`); each entry records `balance_after_minor`. Payments are cash/card and capped by outstanding; returns reduce debt first and only refund already-paid excess through `return_settlements`. Expected drawer cash is the shift’s opening cash snapshot + cash treasury entries for that shift; credit principal, card collections, and debt reductions never change drawer cash. Never treat a credit return’s payment method as its monetary refund method.
- **Treasury:** `treasury_accounts` tracks cash/card/bank/wallet components; `treasury_ledger_entries` is append-only and authoritative, with the total derived from components. All money inflows/outflows post there. Restocks can split across POS components and external methods through `stock_purchase_payments`; only POS allocations reduce treasury. No component may go negative, so a cash refund is rejected when the cash component is short even if the total pool is larger. Login no longer asks for an opening float; shifts snapshot the cash component and reconcile counted cash against snapshot + shift cash entries.
- **CI/release:** `.github/workflows/ci.yml` runs format, Clippy, and tests on Ubuntu, Windows, and macOS; `.github/workflows/release-windows.yml` builds an unsigned Windows standalone executable zip on manual dispatch or a published GitHub release. Do not claim a release workflow succeeded locally; it requires GitHub Actions. Signing/installer details remain pending.
- Role model is now two-tier: admins manage users/catalog/settings/backups and all stock; cashiers sell, process in-window returns, view reports, and may add stock only with an admin-issued usage-limited key. Late or undated returns require an admin. The legacy role column is authoritative again; do not treat it as compatibility-only.
- `/docs` remains local-only and excluded from the remote repo. Do not reference removed historical `TASKS.md`, audit-file, or routing-table paths.
- **Icons:** never use emoji, text glyphs, or inline `<svg>` in UI code. Use the offline Lucide set: SVGs live in `assets/icons/`, and the reusable `Icon { name, size, color, class }` component (`src/components/icon.rs`, re-exported from `ui.rs`) embeds them via `include_str!`. To add one, drop the SVG in `assets/icons/` and add a `raw_svg` match arm. Window/app icon is `assets/7-logo.png`.

---

# Dioxus 0.7 — framework reference

These are general [Dioxus 0.7](https://dioxuslabs.com/learn/0.7) conventions. Dioxus 0.7 changes every API in Dioxus; `cx`, `Scope`, and `use_state` are gone. Use up-to-date documentation only. Provide concise code examples with detailed descriptions.

**Project scope (this repo):** `dioxus = { version = "0.7.1", features = ["router"] }`, `desktop = ["dioxus/desktop"]`; **desktop-only**. `main.rs` launches through `LaunchBuilder::desktop`; Cargo enables `dioxus/desktop`, **not** `web`, `server`, `webview`-only, or `fullstack`. This app does **not** use web/server builds, server functions, or hydration, and `make web`/`make mobile` were removed. Run desktop hot reload with `make desktop` (which uses `dx serve --platform desktop`); verify with `make verify`. The `dx serve`, `web`/`webview`/`server`, **Fullstack**, server-function, and **Hydration** sections below are **generic framework reference only**, not this project's configuration. The project rules above take precedence; do not infer `web`/`server`/`fullstack` usage from them.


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
