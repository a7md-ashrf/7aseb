use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::nav::{CashierTopBar, Sidebar};
use crate::components::ui::{LanguageToggle, MoneyText};
use crate::routes::Route;
use crate::services::services;
use crate::views::auth::{ChangePasswordForm, LoginForm, SetupForm};

const LOGO: Asset = asset!("/assets/7-logo.png");

#[component]
pub fn AuthSplit(children: Element) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    rsx! {
        div { class: "auth-page",
            div { class: "auth-brand",
                div { class: "auth-brand-top",
                    div { class: "brand-lockup",
                        div { class: "brand-mark large",
                            img { src: LOGO, alt: "7aseb", width: "64", height: "64" }
                        }
                        div {
                            strong { "{tr(\"app_name\")}" }
                            span { "{tr(\"app_tagline\")}" }
                        }
                    }
                }
                div { class: "auth-brand-body",
                    h1 { "{tr(\"setup_title\")}" }
                    p { "{tr(\"app_tagline\")}" }
                    ul { class: "auth-points",
                        li {
                            span { class: "auth-point-icon", "✓" }
                            span { "{tr(\"nav.sell\")} — {tr(\"search_placeholder\")}" }
                        }
                        li {
                            span { class: "auth-point-icon", "✓" }
                            span { "{tr(\"partial_refund\")}" }
                        }
                        li {
                            span { class: "auth-point-icon", "✓" }
                            span { "{tr(\"backups\")}" }
                        }
                    }
                }
                div { class: "auth-brand-footer",
                    span { class: "muted small light", "7aseb POS" }
                }
            }
            div { class: "auth-form-side",
                div { class: "auth-form-top",
                    LanguageToggle {}
                }
                div { class: "auth-form-wrap", {children} }
                p { class: "auth-footnote muted small", "{tr(\"app_name\")} · v{crate::services::APP_VERSION}" }
            }
        }
    }
}

#[component]
pub fn AuthLayout() -> Element {
    rsx! {
        AuthSplit { Outlet::<Route> {} }
    }
}

#[component]
pub fn AppLayout() -> Element {
    let mut state = use_context::<AppState>();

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

    if state.session.read().is_none() {
        if *state.has_users.read() {
            return rsx! { AuthSplit { LoginForm {} } };
        }
        return rsx! { AuthSplit { SetupForm {} } };
    }

    if state.pending_user.read().is_some() {
        return rsx! { AuthSplit { ChangePasswordForm {} } };
    }

    let is_admin = state.is_admin();
    rsx! {
        div { class: "app-frame",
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
        if *state.locked.read() {
            LockOverlay {}
        }
    }
}

#[component]
pub fn LockOverlay() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let mut password = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);
    let user = state.user();
    let submit_user = user.clone();
    let navigator = use_navigator();
    let mut submit = move |_| {
        let Some(user) = submit_user.clone() else {
            return;
        };
        let value = password.read().clone();
        if value.is_empty() {
            error.set(Some(tr("required").to_string()));
            return;
        }
        let services = services();
        match crate::services::auth::unlock(&services.db, services.hasher.as_ref(), &user, &value) {
            Ok(()) => {
                error.set(None);
                password.set(String::new());
                state.locked.set(false);
                state.touch();
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };
    rsx! {
        div { class: "lock-overlay",
            div { class: "lock-card",
                div { class: "brand-mark large lock-mark",
                    img { src: LOGO, alt: "7aseb", width: "56", height: "56" }
                }
                h2 { "{tr(\"lock_title\")}" }
                if let Some(user) = &user {
                    p { class: "muted", "{user.display_name}" }
                }
                p { class: "muted small", "{tr(\"lock_hint\")}" }
                form {
                    class: "stack",
                    onsubmit: move |event| {
                        event.prevent_default();
                        submit(());
                    },
                    label { class: "field",
                        span { "{tr(\"password\")}" }
                        input {
                            r#type: "password",
                            dir: "ltr",
                            value: "{password}",
                            autofocus: true,
                            oninput: move |event| password.set(event.value()),
                        }
                    }
                    if let Some(message) = error.read().clone() {
                        p { class: "field-error", role: "alert", "{message}" }
                    }
                    button { class: "btn btn-primary btn-block", r#type: "submit", "{tr(\"unlock\")}" }
                }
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

#[component]
pub fn ForbiddenPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let navigator = use_navigator();
    rsx! {
        div { class: "centered-page",
            div { class: "empty-state card",
                div { class: "empty-icon", "🔒" }
                h2 { "{tr(\"forbidden_title\")}" }
                p { class: "muted", "{tr(\"forbidden_hint\")}" }
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    onclick: move |_| { navigator.push(Route::Sell {}); },
                    "{tr(\"go_sell\")}"
                }
            }
        }
    }
}

#[component]
pub fn NotFoundPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let navigator = use_navigator();
    rsx! {
        div { class: "centered-page",
            div { class: "empty-state card",
                div { class: "empty-icon", "404" }
                h2 { "{tr(\"not_found_title\")}" }
                p { class: "muted", "{tr(\"not_found_hint\")}" }
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    onclick: move |_| { navigator.push(Route::Sell {}); },
                    "{tr(\"go_sell\")}"
                }
            }
        }
    }
}

#[component]
pub fn ShiftMiniCard() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let actor = state.actor();
    let summary = actor.and_then(|actor| {
        crate::services::shifts::current_summary(&services().db, &actor)
            .ok()
            .flatten()
    });
    match summary {
        Some(summary) => rsx! {
            div { class: "shift-mini",
                div {
                    span { class: "muted small", "{tr(\"expected_cash\")}" }
                    MoneyText { minor: summary.expected_cash_minor, symbol: symbol.clone() }
                }
                div {
                    span { class: "muted small", "{tr(\"sales_count\")}" }
                    strong { dir: "ltr", "{summary.sales_count}" }
                }
                div {
                    span { class: "muted small", "{tr(\"refunds\")}" }
                    MoneyText { minor: summary.refunds_total_minor, symbol }
                }
            }
        },
        None => rsx! {
            p { class: "muted", "{tr(\"no_active_shift\")}" }
        },
    }
}
