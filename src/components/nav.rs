use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{ConfirmDialog, Icon, LanguageToggle, PosWatermark};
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
            span { class: "nav-icon", aria_hidden: "true",
                Icon { name: icon, size: 18 }
            }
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
    let mut show_end_shift = use_signal(|| false);
    let products_active = matches!(
        route,
        Route::Products {} | Route::ProductNew {} | Route::ProductEdit { .. }
    );
    rsx! {
        aside { class: "sidebar", aria_label: "sidebar",
            div { class: "sidebar-brand",
                div { class: "brand-mark",
                    img {
                        src: LOGO,
                        alt: "7aseb",
                        width: "40",
                        height: "40",
                    }
                }
                div {
                    strong { "{tr(\"app_name\")}" }
                    span { "{state.settings.read().store_name}" }
                }
            }
            PosWatermark {}
            nav { class: "sidebar-nav",
                p { class: "nav-group-label", "{tr(\"nav.selling\")}" }
                NavItem {
                    route: Route::Sell {},
                    label: tr("nav.sell").to_string(),
                    icon: "shopping-cart",
                    active: matches!(route, Route::Sell {}),
                }
                NavItem {
                    route: Route::Returns {},
                    label: tr("nav.returns").to_string(),
                    icon: "rotate-ccw",
                    active: matches!(route, Route::Returns {}),
                }
                NavItem {
                    route: Route::ShiftPage {},
                    label: tr("nav.shift").to_string(),
                    icon: "clock",
                    active: matches!(route, Route::ShiftPage {}),
                }

                p { class: "nav-group-label", "{tr(\"nav.catalog\")}" }
                NavItem {
                    route: Route::Products {},
                    label: tr("nav.products").to_string(),
                    icon: "package",
                    active: products_active,
                }
                NavItem {
                    route: Route::Categories {},
                    label: tr("nav.categories").to_string(),
                    icon: "tags",
                    active: matches!(route, Route::Categories {}),
                }
                NavItem {
                    route: Route::Inventory {},
                    label: tr("nav.inventory").to_string(),
                    icon: "boxes",
                    active: matches!(route, Route::Inventory {}),
                }
                NavItem {
                    route: Route::StockAuthorizationPage {},
                    label: tr("stock_authorizations").to_string(),
                    icon: "key-round",
                    active: matches!(route, Route::StockAuthorizationPage {}),
                }

                p { class: "nav-group-label", "{tr(\"nav.inventory_group\")}" }
                NavItem {
                    route: Route::Sales {},
                    label: tr("nav.sales").to_string(),
                    icon: "receipt",
                    active: matches!(route, Route::Sales {} | Route::SaleDetailPage { .. }),
                }
                NavItem {
                    route: Route::DebtsPage {},
                    label: tr("debts").to_string(),
                    icon: "wallet",
                    active: matches!(route, Route::DebtsPage {} | Route::DebtDetailPage { .. }),
                }
                NavItem {
                    route: Route::CustomersPage {},
                    label: tr("debt_customers").to_string(),
                    icon: "users",
                    active: matches!(route, Route::CustomersPage {} | Route::CustomerDetailPage { .. }),
                }
                NavItem {
                    route: Route::ReportsPage {},
                    label: tr("nav.reports").to_string(),
                    icon: "bar-chart-3",
                    active: matches!(route, Route::ReportsPage {}),
                }

                p { class: "nav-group-label", "{tr(\"nav.administration\")}" }
                NavItem {
                    route: Route::Dashboard {},
                    label: tr("nav.dashboard").to_string(),
                    icon: "layout-dashboard",
                    active: matches!(route, Route::Dashboard {}),
                }
                if is_admin {
                    NavItem {
                        route: Route::Users {},
                        label: tr("nav.users").to_string(),
                        icon: "users",
                        active: matches!(route, Route::Users {}),
                    }
                    NavItem {
                        route: Route::TreasuryPage {},
                        label: tr("treasury").to_string(),
                        icon: "wallet",
                        active: matches!(route, Route::TreasuryPage {}),
                    }
                    NavItem {
                        route: Route::SettingsPage {},
                        label: tr("nav.settings").to_string(),
                        icon: "settings",
                        active: matches!(route, Route::SettingsPage {}),
                    }
                    NavItem {
                        route: Route::BackupsPage {},
                        label: tr("nav.backups").to_string(),
                        icon: "database-backup",
                        active: matches!(route, Route::BackupsPage {}),
                    }
                    NavItem {
                        route: Route::DiagnosticsPage {},
                        label: tr("nav.diagnostics").to_string(),
                        icon: "activity",
                        active: matches!(route, Route::DiagnosticsPage {}),
                    }
                }
                NavItem {
                    route: Route::AuditPage {},
                    label: tr("nav.audit").to_string(),
                    icon: "clipboard-list",
                    active: matches!(route, Route::AuditPage {}),
                }
                NavItem {
                    route: Route::Account {},
                    label: tr("nav.account").to_string(),
                    icon: "user-cog",
                    active: matches!(route, Route::Account {}),
                }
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
                        Icon { name: "lock", size: 16 }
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
                            if has_open_shift {
                                show_end_shift.set(true);
                            } else {
                                match state.sign_out() {
                                    Ok(()) => {
                                        navigator.push(Route::Login {});
                                    }
                                    Err(error) => state.fail_error(&error),
                                }
                            }
                        },
                        Icon { name: "log-out", size: 16 }
                    }
                }
            }
        }

        if *show_end_shift.read() {
            ConfirmDialog {
                title: tr("end_shift").to_string(),
                message: tr("close_shift_confirm").to_string(),
                confirm_label: tr("end_shift").to_string(),
                danger: true,
                on_confirm: move |_| {
                    show_end_shift.set(false);
                    match state.sign_out() {
                        Ok(()) => {
                            state.ok("shift_ended");
                            navigator.push(Route::Login {});
                        }
                        Err(error) => state.fail_error(&error),
                    }
                },
                on_cancel: move |_| show_end_shift.set(false),
            }
        }
    }
}
