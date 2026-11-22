use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{LanguageToggle, MoneyText};
use crate::platform::clock::format_time;
use crate::routes::Route;

const LOGO: Asset = asset!("/assets/7-logo.png");

#[component]
fn NavItem(route: Route, label: String, icon: String, active: bool) -> Element {
    let navigator = use_navigator();
    let class = if active {
        "nav-item active"
    } else {
        "nav-item"
    };
    rsx! {
        button {
            class,
            r#type: "button",
            aria_current: if active { "page" } else { "false" },
            onclick: move |_| {
                navigator.push(route.clone());
            },
            span { class: "nav-icon", aria_hidden: "true", "{icon}" }
            span { "{label}" }
        }
    }
}

#[component]
pub fn Sidebar() -> Element {
    let mut state = use_context::<AppState>();
    let route = use_route::<Route>();
    let navigator = use_navigator();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let user = state.user();
    let is_admin = state.is_admin();
    let products_active = matches!(
        route,
        Route::Products {} | Route::ProductNew {} | Route::ProductEdit { .. }
    );
    let returns_active = matches!(route, Route::AdminReturns {});
    rsx! {
        aside { class: "sidebar", aria_label: "sidebar",
            div { class: "sidebar-brand",
                div { class: "brand-mark",
                    img { src: LOGO, alt: "7aseb", width: "40", height: "40" }
                }
                div {
                    strong { "{tr(\"app_name\")}" }
                    span { "{tr(\"admin_panel\")}" }
                }
            }
            nav { class: "sidebar-nav",
                p { class: "nav-group-label", "{tr(\"nav.selling\")}" }
                NavItem { route: Route::Sell {}, label: tr("nav.sell").to_string(), icon: "▣", active: matches!(route, Route::Sell {}) }
                NavItem { route: Route::Returns {}, label: tr("nav.returns").to_string(), icon: "↩", active: matches!(route, Route::Returns {}) }
                NavItem { route: Route::ShiftPage {}, label: tr("nav.shift").to_string(), icon: "◷", active: matches!(route, Route::ShiftPage {}) }

                p { class: "nav-group-label", "{tr(\"nav.catalog\")}" }
                NavItem { route: Route::Products {}, label: tr("nav.products").to_string(), icon: "▤", active: products_active }
                NavItem { route: Route::Categories {}, label: tr("nav.categories").to_string(), icon: "▥", active: matches!(route, Route::Categories {}) }
                NavItem { route: Route::Inventory {}, label: tr("nav.inventory").to_string(), icon: "◎", active: matches!(route, Route::Inventory {}) }

                p { class: "nav-group-label", "{tr(\"nav.inventory_group\")}" }
                NavItem { route: Route::Sales {}, label: tr("nav.sales").to_string(), icon: "≡", active: matches!(route, Route::Sales {} | Route::SaleDetailPage { .. }) }
                NavItem { route: Route::AdminReturns {}, label: tr("nav.returns").to_string(), icon: "↺", active: returns_active }
                NavItem { route: Route::ReportsPage {}, label: tr("nav.reports").to_string(), icon: "◫", active: matches!(route, Route::ReportsPage {}) }

                p { class: "nav-group-label", "{tr(\"nav.administration\")}" }
                NavItem { route: Route::Dashboard {}, label: tr("nav.dashboard").to_string(), icon: "⌂", active: matches!(route, Route::Dashboard {}) }
                if is_admin {
                    NavItem { route: Route::Users {}, label: tr("nav.users").to_string(), icon: "◉", active: matches!(route, Route::Users {}) }
                    NavItem { route: Route::SettingsPage {}, label: tr("nav.settings").to_string(), icon: "⚙", active: matches!(route, Route::SettingsPage {}) }
                    NavItem { route: Route::BackupsPage {}, label: tr("nav.backups").to_string(), icon: "❐", active: matches!(route, Route::BackupsPage {}) }
                    NavItem { route: Route::AuditPage {}, label: tr("nav.audit").to_string(), icon: "☰", active: matches!(route, Route::AuditPage {}) }
                    NavItem { route: Route::DiagnosticsPage {}, label: tr("nav.diagnostics").to_string(), icon: "◇", active: matches!(route, Route::DiagnosticsPage {}) }
                }
                NavItem { route: Route::Account {}, label: tr("nav.account").to_string(), icon: "◌", active: matches!(route, Route::Account {}) }
            }
            div { class: "sidebar-footer",
                if let Some(user) = &user {
                    div { class: "sidebar-user",
                        div { class: "avatar", "{user.display_name.chars().next().unwrap_or('7')}" }
                        div {
                            strong { "{user.display_name}" }
                            span { class: "muted small", dir: "ltr", "@{user.username}" }
                        }
                    }
                }
                div { class: "sidebar-actions",
                    LanguageToggle { compact: true }
                    button {
                        class: "icon-btn light",
                        r#type: "button",
                        aria_label: "{tr(\"lock\")}",
                        onclick: move |_| {
                            state.lock_screen();
                        },
                        "◍"
                    }
                    button {
                        class: "icon-btn light",
                        r#type: "button",
                        aria_label: "{tr(\"logout\")}",
                        onclick: move |_| {
                            let has_open_shift = state
                                .session
                                .read()
                                .as_ref()
                                .and_then(|session| session.shift.as_ref())
                                .is_some();
                            if has_open_shift && state.settings.read().cash_drawer_enabled {
                                navigator.push(Route::ShiftPage {});
                            } else {
                                state.sign_out();
                                navigator.push(Route::Login {});
                            }
                        },
                        "⏻"
                    }
                }
            }
        }
    }
}

#[component]
pub fn CashierTopBar() -> Element {
    let mut state = use_context::<AppState>();
    let navigator = use_navigator();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let user = state.user();
    let shift = state
        .session
        .read()
        .as_ref()
        .and_then(|session| session.shift.clone());
    rsx! {
        header { class: "cashier-topbar",
            div { class: "topbar-brand",
                div { class: "brand-mark small",
                    img { src: LOGO, alt: "7aseb", width: "32", height: "32" }
                }
                div { class: "topbar-brand-text",
                    strong { "{tr(\"app_name\")}" }
                    span { "{tr(\"cashier_panel\")}" }
                }
            }
            nav { class: "topbar-nav",
                button {
                    class: "topbar-link",
                    r#type: "button",
                    onclick: move |_| { navigator.push(Route::Sell {}); },
                    "{tr(\"nav.sell\")}"
                }
                button {
                    class: "topbar-link",
                    r#type: "button",
                    onclick: move |_| { navigator.push(Route::Returns {}); },
                    "{tr(\"nav.returns\")}"
                }
                button {
                    class: "topbar-link",
                    r#type: "button",
                    onclick: move |_| { navigator.push(Route::ShiftPage {}); },
                    "{tr(\"nav.shift\")}"
                }
            }
            div { class: "topbar-user",
                if let Some(shift) = shift {
                    span { class: "shift-chip",
                        span { class: "pulse-dot" }
                        span { "{tr(\"shift_open\")}" }
                        span { class: "muted small", dir: "ltr", "{format_time(shift.started_at)}" }
                    }
                }
                if let Some(user) = user {
                    div { class: "topbar-user-name",
                        span { class: "muted small", "{tr(\"signed_in_as\")}" }
                        strong { "{user.display_name}" }
                    }
                }
                LanguageToggle { compact: true }
                button {
                    class: "btn btn-secondary btn-sm",
                    r#type: "button",
                    onclick: move |_| {
                        state.lock_screen();
                    },
                    "{tr(\"lock\")}"
                }
                button {
                    class: "btn btn-primary btn-sm",
                    r#type: "button",
                    onclick: move |_| {
                        navigator.push(Route::ShiftPage {});
                    },
                    "{tr(\"end_shift\")}"
                }
            }
        }
    }
}

#[component]
pub fn ShiftChip(#[props(default)] show_amount: bool) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let summary = crate::services::shifts::current_summary(
        &crate::services::services().db,
        &state.actor().unwrap(),
    )
    .ok()
    .flatten();
    match summary {
        Some(summary) => rsx! {
            div { class: "shift-summary-chip",
                div { span { class: "muted small", "{tr(\"expected_cash\")}" } MoneyText { minor: summary.expected_cash_minor, symbol: state.settings.read().currency_symbol.clone() } }
                if show_amount {
                    div { span { class: "muted small", "{tr(\"sales_count\")}" } strong { dir: "ltr", "{summary.sales_count}" } }
                }
            }
        },
        None => rsx! {},
    }
}
