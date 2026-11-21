use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::nav::{CashierTopBar, Sidebar};
use crate::components::ui::{LanguageToggle, MoneyText};
use crate::routes::Route;
use crate::services::services;
use crate::views::auth::{ChangePasswordForm, LoginForm, SetupForm};

const LOGO: Asset = asset!("/assets/7-logo.png");

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Translation helper. Replaces the `let tr = move |key| i18n::t(lang, key)`
/// line that was repeated in every component. Consider moving it to `i18n/`.
pub fn use_tr() -> impl Fn(&str) -> String + Copy {
    let lang = use_context::<AppState>().lang();
    move |key: &str| crate::i18n::t(lang, key).to_string()
}

/// Which screen the user should see. Computed in one place instead of nested
/// early returns.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Setup,
    Login,
    ChangePassword,
    Ready,
}

#[component]
fn BrandMark(size: u32, #[props(default)] class: String) -> Element {
    let tr = use_tr();
    rsx! {
        div { class: "brand-mark large {class}",
            img {
                src: LOGO,
                alt: "{tr(\"app_name\")}",
                width: "{size}",
                height: "{size}",
            }
        }
    }
}

/// Shared card used by the 403 and 404 pages.
#[component]
fn EmptyState(
    icon: &'static str,
    title_key: &'static str,
    hint_key: &'static str,
) -> Element {
    let tr = use_tr();
    let navigator = use_navigator();
    rsx! {
        div { class: "centered-page",
            div { class: "empty-state card",
                div { class: "empty-icon", "{icon}" }
                h2 { "{tr(title_key)}" }
                p { class: "muted", "{tr(hint_key)}" }
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    onclick: move |_| {
                        navigator.push(Route::Sell {});
                    },
                    "{tr(\"go_sell\")}"
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Auth layout
// ---------------------------------------------------------------------------

/// Shared auth layout with the brand panel. `title_key` is the heading shown
/// on the brand panel, so the login screen no longer says "setup".
#[component]
pub fn AuthSplit(title_key: &'static str, children: Element) -> Element {
    let tr = use_tr();
    rsx! {
        div { class: "auth-page",
            div { class: "auth-brand",
                div { class: "auth-brand-top",
                    div { class: "brand-lockup",
                        BrandMark { size: 64 }
                        div {
                            strong { "{tr(\"app_name\")}" }
                            span { "{tr(\"app_tagline\")}" }
                        }
                    }
                }
                div { class: "auth-brand-body",
                    h1 { "{tr(title_key)}" }
                    p { "{tr(\"app_tagline\")}" }
                    ul { class: "auth-points",
                        for key in ["auth_point_sell", "partial_refund", "backups"] {
                            li { key: "{key}",
                                span {
                                    class: "auth-point-icon",
                                    "aria-hidden": "true",
                                    "✓"
                                }
                                span { "{tr(key)}" }
                            }
                        }
                    }
                }
                div { class: "auth-brand-footer",
                    span { class: "muted small light", "{tr(\"app_name\")}" }
                }
            }
            div { class: "auth-form-side",
                div { class: "auth-form-top", LanguageToggle {} }
                div { class: "auth-form-wrap", {children} }
                p { class: "auth-footnote muted small",
                    "{tr(\"app_name\")} · v{crate::services::APP_VERSION}"
                }
            }
        }
    }
}

#[component]
pub fn AuthLayout() -> Element {
    let route = use_route::<Route>();
    let title_key = if matches!(route, Route::Login {}) {
        "login_title"
    } else {
        "setup_title"
    };
    rsx! {
        AuthSplit { title_key, Outlet::<Route> {} }
    }
}

// ---------------------------------------------------------------------------
// App layout
// ---------------------------------------------------------------------------

#[component]
pub fn AppLayout() -> Element {
    let mut state = use_context::<AppState>();

    // Auto-lock after inactivity.
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(15)).await;
            let minutes = state.settings.read().auto_lock_minutes;
            let has_session = state.session.read().is_some();
            let locked = *state.locked.read();
            if minutes > 0 && has_session && !locked {
                let idle = crate::platform::clock::now_ms() - *state.last_activity.read();
                if idle >= minutes * 60_000 {
                    state.locked.set(true);
                }
            }
        }
    });

    let stage = use_memo(move || {
        if state.session.read().is_none() {
            if *state.has_users.read() {
                Stage::Login
            } else {
                Stage::Setup
            }
        } else if state.pending_user.read().is_some() {
            Stage::ChangePassword
        } else {
            Stage::Ready
        }
    });

    match stage() {
        Stage::Setup => rsx! {
            AuthSplit { title_key: "setup_title", SetupForm {} }
        },
        Stage::Login => rsx! {
            AuthSplit { title_key: "login_title", LoginForm {} }
        },
        Stage::ChangePassword => rsx! {
            AuthSplit { title_key: "change_password_title", ChangePasswordForm {} }
        },
        Stage::Ready => {
            let is_admin = state.is_admin();
            let locked = *state.locked.read();
            rsx! {
                // `inert` makes everything behind the lock screen unfocusable
                // (keyboard, barcode scanner) while keeping page state alive.
                div { class: "app-frame", "inert": locked,
                    if is_admin {
                        Sidebar {}
                        div { class: "app-main",
                            main { class: "page", Outlet::<Route> {} }
                        }
                    } else {
                        div { class: "cashier-frame",
                            CashierTopBar {}
                            main { class: "page cashier-page", Outlet::<Route> {} }
                        }
                    }
                }
                if locked {
                    LockOverlay {}
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Lock screen
// ---------------------------------------------------------------------------

#[component]
pub fn LockOverlay() -> Element {
    let mut state = use_context::<AppState>();
    let tr = use_tr();
    let navigator = use_navigator();
    let mut password = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);
    let mut busy = use_signal(|| false);
    let user = state.user();
    let submit_user = user.clone();

    let mut submit = move || {
        if *busy.read() {
            return;
        }
        let Some(user) = submit_user.clone() else {
            return;
        };
        let value = password.read().clone();
        if value.is_empty() {
            error.set(Some(tr("required")));
            return;
        }
        busy.set(true);
        // Password hashing is slow by design: keep it off the UI thread.
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                crate::services::auth::unlock(
                    &services.db,
                    services.hasher.as_ref(),
                    &user,
                    &value,
                )
                .map_err(|failure| failure.key.to_string())
            })
            .await;
            match result {
                Ok(Ok(())) => {
                    error.set(None);
                    password.set(String::new());
                    state.locked.set(false);
                    state.touch();
                }
                Ok(Err(key)) => error.set(Some(tr(&key))),
                Err(_) => error.set(Some(tr("unexpected_error"))),
            }
            busy.set(false);
        });
    };

    rsx! {
        div {
            class: "lock-overlay",
            role: "dialog",
            "aria-modal": "true",
            "aria-labelledby": "lock-title",
            div { class: "lock-card",
                BrandMark { size: 56, class: "lock-mark" }
                h2 { id: "lock-title", "{tr(\"lock_title\")}" }
                if let Some(user) = &user {
                    p { class: "muted", "{user.display_name}" }
                }
                p { class: "muted small", "{tr(\"lock_hint\")}" }
                form {
                    class: "stack",
                    onsubmit: move |event| {
                        event.prevent_default();
                        submit();
                    },
                    label { class: "field",
                        span { "{tr(\"password\")}" }
                        input {
                            r#type: "password",
                            dir: "ltr",
                            value: "{password}",
                            disabled: *busy.read(),
                            onmounted: move |event| async move {
                                let _ = event.set_focus(true).await;
                            },
                            oninput: move |event| password.set(event.value()),
                        }
                    }
                    if let Some(message) = error.read().clone() {
                        p { class: "field-error", role: "alert", "{message}" }
                    }
                    button {
                        class: "btn btn-primary btn-block",
                        r#type: "submit",
                        disabled: *busy.read(),
                        "{tr(\"unlock\")}"
                    }
                }
                // Sending the user to /login on sign-out also stops the next
                // person from landing on the previous user's page.
                button {
                    class: "btn btn-ghost btn-sm",
                    r#type: "button",
                    onclick: move |_| {
                        state.sign_out();
                        navigator.push(Route::Login {});
                    },
                    "{tr(\"logout\")}"
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Error pages
// ---------------------------------------------------------------------------

#[component]
pub fn ForbiddenPage() -> Element {
    rsx! {
        EmptyState {
            icon: "🔒",
            title_key: "forbidden_title",
            hint_key: "forbidden_hint",
        }
    }
}

#[component]
pub fn NotFoundPage() -> Element {
    rsx! {
        EmptyState {
            icon: "404",
            title_key: "not_found_title",
            hint_key: "not_found_hint",
        }
    }
}

// ---------------------------------------------------------------------------
// Shift card
// ---------------------------------------------------------------------------

#[component]
pub fn ShiftMiniCard() -> Element {
    let state = use_context::<AppState>();
    let tr = use_tr();
    let symbol = state.settings.read().currency_symbol.clone();

    // Refresh tick. If AppState has (or gets) a global "data version" signal
    // that you bump after sales/refunds/shift changes, read it in the resource
    // below instead and delete this timer.
    let mut refresh = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            refresh += 1;
        }
    });

    // The DB query runs off the UI thread and re-runs when the actor or the
    // refresh tick changes, instead of querying inside render.
    let summary = use_resource(move || {
        let actor = state.actor();
        let _tick = *refresh.read();
        async move {
            let actor = actor?;
            tokio::task::spawn_blocking(move || {
                crate::services::shifts::current_summary(&services().db, &actor)
                    .ok()
                    .flatten()
            })
            .await
            .ok()
            .flatten()
        }
    });

    let value = summary.read();
    match &*value {
        // First load still running.
        None => rsx! {
            p { class: "muted small", "…" }
        },
        Some(None) => rsx! {
            p { class: "muted", "{tr(\"no_active_shift\")}" }
        },
        Some(Some(summary)) => rsx! {
            div { class: "shift-mini",
                div {
                    span { class: "muted small", "{tr(\"expected_cash\")}" }
                    MoneyText {
                        minor: summary.expected_cash_minor,
                        symbol: symbol.clone(),
                    }
                }
                div {
                    span { class: "muted small", "{tr(\"sales_count\")}" }
                    strong { dir: "ltr", "{summary.sales_count}" }
                }
                div {
                    span { class: "muted small", "{tr(\"refunds\")}" }
                    MoneyText {
                        minor: summary.refunds_total_minor,
                        symbol: symbol.clone(),
                    }
                }
            }
        },
    }
}