use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{
    Badge, EmptyState, Icon, MoneyText, PageHeader, SectionCard, Spinner, StatCard,
};
use crate::domain::product::Product;
use crate::platform::clock::format_datetime;
use crate::routes::Route;
use crate::services::{catalog, reports, services};

#[component]
pub fn DashboardPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let show_low_stock = state.settings.read().low_stock_visible_on_dashboard;

    let stats = use_resource(move || async move {
        let db = services().db.clone();
        let actor = state.actor();
        tokio::task::spawn_blocking(move || match actor {
            Some(actor) => reports::dashboard(&actor, &db),
            None => Err(crate::domain::errors::AppError::new("login_required")),
        })
        .await
        .unwrap_or_else(|error| {
            Err(crate::domain::errors::err_detail(
                "error.database",
                error.to_string(),
            ))
        })
    });

    let low_stock = use_resource(move || async move {
        let db = services().db.clone();
        let actor = state.actor();
        tokio::task::spawn_blocking(move || match actor {
            Some(actor) => catalog::low_stock(&actor, &db, 6),
            None => Ok(Vec::new()),
        })
        .await
        .unwrap_or_else(|error| {
            Err(crate::domain::errors::err_detail(
                "error.database",
                error.to_string(),
            ))
        })
    });

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("nav.dashboard").to_string(),
                subtitle: Some(tr("dashboard_welcome").to_string()),
                actions: rsx! {
                    Link { to: Route::Sell {}, class: "btn btn-primary", "{tr(\"go_sell\")}" }
                },
            }

            match stats() {
                None => rsx! {
                    Spinner { label: Some(tr("loading").to_string()) }
                },
                Some(Err(failure)) => rsx! {
                    EmptyState {
                        title: tr(&failure.key).to_string(),
                        hint: failure.detail.clone(),
                        icon: Some("alert-circle".to_string()),
                    }
                },
                Some(Ok(data)) => rsx! {
                    div { class: "stat-grid",
                        StatCard {
                            label: tr("today_sales").to_string(),
                            value: format!(
                                "{} / {}",
                                data.today_sales_count,
                                crate::domain::money::format_minor(data.today_gross_minor),
                            ),
                            hint: Some(symbol.clone()),
                            tone: Some("tone-green".to_string()),
                            icon: Some("trending-up".to_string()),
                        }
                        StatCard {
                            label: tr("today_net_sales").to_string(),
                            value: crate::domain::money::format_minor(data.today_net_minor),
                            hint: Some(
                                format!(
                                    "{}: {} · {}",
                                    tr("tax"),
                                    crate::domain::money::format_minor(data.today_net_tax_minor),
                                    tr("by_sale_date"),
                                ),
                            ),
                            tone: Some("tone-blue".to_string()),
                            icon: Some("coins".to_string()),
                        }
                        StatCard {
                            label: tr("today_refunds").to_string(),
                            value: format!(
                                "{} / {}",
                                data.today_refunds_count,
                                crate::domain::money::format_minor(data.today_refund_total_minor),
                            ),
                            hint: Some(format!("{} · {}", symbol, tr("by_refund_date"))),
                            tone: Some("tone-red".to_string()),
                            icon: Some("trending-down".to_string()),
                        }
                        StatCard {
                            label: tr("debt_outstanding").to_string(),
                            value: crate::domain::money::format_minor(data.total_outstanding_debt_minor),
                            hint: Some(symbol.clone()),
                            tone: Some("tone-amber".to_string()),
                            icon: Some("wallet".to_string()),
                        }
                        StatCard {
                            label: tr("today_collections").to_string(),
                            value: crate::domain::money::format_minor(
                                data
                                    .today_debt_cash_collections_minor
                                    .saturating_add(data.today_debt_card_collections_minor),
                            ),
                            hint: Some(format!("{} · {}", symbol, tr("by_payment_date"))),
                            tone: Some("tone-green".to_string()),
                            icon: Some("banknote".to_string()),
                        }
                        StatCard {
                            label: tr("low_stock_count").to_string(),
                            value: data.low_stock_count.to_string(),
                            hint: Some(tr("products_count").to_string()),
                            tone: Some("tone-amber".to_string()),
                            icon: Some("alert-triangle".to_string()),
                        }
                        StatCard {
                            label: tr("products_count").to_string(),
                            value: data.total_products.to_string(),
                            hint: Some(format!("{} {}", data.users_count, tr("users_count"))),
                            tone: Some("tone-blue".to_string()),
                            icon: Some("package".to_string()),
                        }
                    }

                    div { class: "dashboard-grid",
                        SectionCard {
                            title: tr("active_shift").to_string(),
                            subtitle: data.active_shift
                                .as_ref()
                                .map(|shift| {
                                    format!("{} · {}", shift.user_name, format_datetime(shift.started_at))
                                }),
                            if let Some(shift) = data.active_shift.as_ref() {
                                div { class: "shift-mini",
                                    div { class: "shift-mini-user",
                                        span { class: "avatar", "{shift.user_name.chars().next().unwrap_or('7')}" }
                                        div {
                                            strong { "{shift.user_name}" }
                                            span { class: "muted small",
                                                "{tr(\"opened_at\")} {format_datetime(shift.started_at)}"
                                            }
                                        }
                                    }
                                    div { class: "shift-mini-cash",
                                        span { class: "muted small", "{tr(\"expected_cash\")}" }
                                        MoneyText {
                                            minor: data.active_shift_expected_cash_minor.unwrap_or(0),
                                            symbol: symbol.clone(),
                                        }
                                    }
                                    Link {
                                        to: Route::ShiftPage {},
                                        class: "btn btn-secondary btn-sm",
                                        "{tr(\"view_all\")}"
                                    }
                                }
                            } else {
                                EmptyState {
                                    title: tr("no_active_shift").to_string(),
                                    hint: Some(tr("shift_open_hint").to_string()),
                                    icon: Some("clock".to_string()),
                                }
                            }
                        }

                        SectionCard { title: tr("quick_actions").to_string(),
                            div { class: "quick-grid",
                                Link { to: Route::Sell {}, class: "quick-action",
                                    span { class: "quick-icon",
                                        Icon { name: "shopping-cart", size: 18 }
                                    }
                                    span { "{tr(\"nav.sell\")}" }
                                }
                                Link { to: Route::Products {}, class: "quick-action",
                                    span { class: "quick-icon",
                                        Icon { name: "package", size: 18 }
                                    }
                                    span { "{tr(\"nav.products\")}" }
                                }
                                Link { to: Route::Returns {}, class: "quick-action",
                                    span { class: "quick-icon",
                                        Icon { name: "rotate-ccw", size: 18 }
                                    }
                                    span { "{tr(\"nav.returns\")}" }
                                }
                                Link { to: Route::ReportsPage {}, class: "quick-action",
                                    span { class: "quick-icon",
                                        Icon { name: "bar-chart-3", size: 18 }
                                    }
                                    span { "{tr(\"nav.reports\")}" }
                                }
                            }
                        }
                    }

                    if !data.ledger_mismatches.is_empty() {
                        div { class: "callout danger",
                            strong { "{tr(\"ledger_mismatch\")}" }
                            p { class: "muted small", "{tr(\"reconcile\")}" }
                            Link { to: Route::Inventory {}, class: "btn btn-danger btn-sm", "{tr(\"nav.inventory\")}" }
                        }
                    }

                    if show_low_stock {
                        SectionCard {
                            title: tr("low_stock_items").to_string(),
                            actions: rsx! {
                                Link { to: Route::Inventory {}, class: "btn btn-ghost btn-sm", "{tr(\"view_all\")}" }
                            },
                            match low_stock() {
                                None => rsx! {
                                    Spinner {}
                                },
                                Some(Err(failure)) => rsx! {
                                    EmptyState {
                                        title: tr(&failure.key).to_string(),
                                        icon: Some("alert-circle".to_string()),
                                    }
                                },
                                Some(Ok(items)) => {
                                    if items.is_empty() {
                                        rsx! {
                                            EmptyState {
                                                title: tr("no_low_stock").to_string(),
                                                icon: Some("check-circle".to_string()),
                                            }
                                        }
                                    } else {
                                        rsx! {
                                            div { class: "low-stock-list",
                                                for product in items.iter().cloned() {
                                                    LowStockRow { key: "{product.id}", product, symbol: symbol.clone() }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[component]
fn LowStockRow(product: Product, symbol: String) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let tone = if product.stock_qty <= 0 {
        "danger"
    } else {
        "warning"
    };
    let label = if product.stock_qty <= 0 {
        tr("out_of_stock")
    } else {
        tr("low_stock")
    };
    rsx! {
        div { class: "low-stock-row",
            div {
                strong { "{product.name}" }
                div { class: "muted small", dir: "ltr", "{product.sku}" }
            }
            div { class: "row gap-sm",
                Badge { label, tone: Some(tone.to_string()) }
                span { class: "stock-pill", dir: "ltr", "{product.stock_qty}" }
                MoneyText {
                    minor: product.effective_price_minor(),
                    symbol: symbol.clone(),
                }
            }
        }
    }
}
