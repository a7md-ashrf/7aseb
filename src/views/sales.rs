use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::receipt::{ReceiptData, ReceiptView};
use crate::components::ui::{Badge, EmptyState, PageHeader, SectionCard, Spinner};
use crate::domain::sale::{PaymentMethod, SaleDetail, SaleStatus};
use crate::i18n::sale_status_key as status_key;
use crate::platform::clock::format_datetime;
use crate::routes::Route;
use crate::services::{reports, services};

#[derive(Clone, PartialEq, Default)]
struct Filters {
    query: String,
    from: String,
    to: String,
    cashier_id: Option<i64>,
    payment: Option<PaymentMethod>,
    status: Option<SaleStatus>,
}

fn status_tone(status: SaleStatus) -> &'static str {
    match status {
        SaleStatus::Completed => "neutral",
        SaleStatus::PartiallyRefunded => "warning",
        SaleStatus::FullyRefunded => "danger",
    }
}

#[component]
pub fn SalesPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let is_admin = state.is_admin();
    let symbol = state.settings.read().currency_symbol.clone();

    let mut input = use_signal(Filters::default);
    let mut applied = use_signal(Filters::default);

    let users = state
        .actor()
        .and_then(|actor| reports::users_for_filter(&actor, &services().db).ok())
        .unwrap_or_default();

    let sales = use_resource(move || {
        let filter = applied.read().clone();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                let from = if filter.from.trim().is_empty() {
                    None
                } else {
                    Some(crate::platform::clock::parse_date_start(&filter.from)?)
                };
                let to = if filter.to.trim().is_empty() {
                    None
                } else {
                    Some(crate::platform::clock::parse_date_end(&filter.to)?)
                };
                reports::sales_report(
                    &actor,
                    &db,
                    reports::SalesReportFilter {
                        from,
                        to,
                        cashier_id: filter.cashier_id,
                        shift_id: None,
                        payment: filter.payment,
                        status: filter.status,
                        query: if filter.query.trim().is_empty() {
                            None
                        } else {
                            Some(filter.query.trim().to_string())
                        },
                        limit: 300,
                    },
                )
            })
            .await
            .unwrap_or_else(|error| {
                Err(crate::domain::errors::err_detail(
                    "error.database",
                    error.to_string(),
                ))
            })
        }
    });

    let mut apply = move || {
        applied.set(input.read().clone());
    };
    let mut clear = move || {
        input.set(Filters::default());
        applied.set(Filters::default());
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("sales_history").to_string(),
                subtitle: Some(tr("sales_report").to_string()),
                actions: rsx! {
                    button { class: "btn btn-secondary", r#type: "button", onclick: move |_| apply(), "{tr(\"refresh\")}" }
                },
            }

            section { class: "card filter-bar",
                div { class: "filter-grid",
                    label { class: "field",
                        span { "{tr(\"search\")}" }
                        input {
                            r#type: "text",
                            dir: "ltr",
                            placeholder: "INV-...",
                            value: "{input.read().query}",
                            oninput: move |event| input.with_mut(|filter| filter.query = event.value()),
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"from\")}" }
                        input {
                            r#type: "date",
                            dir: "ltr",
                            value: "{input.read().from}",
                            oninput: move |event| input.with_mut(|filter| filter.from = event.value()),
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"to\")}" }
                        input {
                            r#type: "date",
                            dir: "ltr",
                            value: "{input.read().to}",
                            oninput: move |event| input.with_mut(|filter| filter.to = event.value()),
                        }
                    }
                    if is_admin {
                        label { class: "field",
                            span { "{tr(\"user\")}" }
                            select {
                                value: input.read().cashier_id.map(|id| id.to_string()).unwrap_or_default(),
                                onchange: move |event| {
                                    input.with_mut(|filter| filter.cashier_id = event.value().parse::<i64>().ok());
                                },
                                option { value: "", "{tr(\"all_users\")}" }
                                for user in users.iter() {
                                    option { key: "{user.id}", value: "{user.id}", "{user.display_name}" }
                                }
                            }
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"filter_payment\")}" }
                        select {
                            value: input.read().payment.map(|value| value.as_str()).unwrap_or_default(),
                            onchange: move |event| {
                                input.with_mut(|filter| {
                                    filter.payment = if event.value().is_empty() {
                                        None
                                    } else {
                                        PaymentMethod::parse(&event.value())
                                    };
                                });
                            },
                            option { value: "", "{tr(\"all_payments\")}" }
                            option { value: "cash", "{tr(\"cash\")}" }
                            option { value: "card", "{tr(\"card\")}" }
                            option { value: "credit", "{tr(\"credit\")}" }
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"status\")}" }
                        select {
                            value: input.read().status.map(|value| value.as_str()).unwrap_or_default(),
                            onchange: move |event| {
                                input.with_mut(|filter| {
                                    filter.status = if event.value().is_empty() {
                                        None
                                    } else {
                                        Some(SaleStatus::parse(&event.value()))
                                    };
                                });
                            },
                            option { value: "", "{tr(\"all_status\")}" }
                            option { value: "completed", "{tr(\"sale_status.completed\")}" }
                            option { value: "partially_refunded",
                                "{tr(\"sale_status.partially_refunded\")}"
                            }
                            option { value: "fully_refunded", "{tr(\"sale_status.fully_refunded\")}" }
                        }
                    }
                }
                div { class: "row gap-sm",
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| apply(),
                        "{tr(\"apply\")}"
                    }
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        onclick: move |_| clear(),
                        "{tr(\"clear_filters\")}"
                    }
                }
            }

            match sales() {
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
                Some(Ok(items)) => {
                    if items.is_empty() {
                        rsx! {
                            EmptyState {
                                title: tr("no_sales").to_string(),
                                hint: Some(tr("date_range").to_string()),
                                icon: Some("receipt".to_string()),
                            }
                        }
                    } else {
                        rsx! {
                            SectionCard { title: format!("{} {}", items.len(), tr("results_count")),
                                div { class: "table-wrap",
                                    table { class: "data-table",
                                        thead {
                                            tr {
                                                th { "{tr(\"receipt_no\")}" }
                                                th { "{tr(\"date_time\")}" }
                                                th { "{tr(\"user\")}" }
                                                th { "{tr(\"payment_method\")}" }
                                                th { "{tr(\"total\")}" }
                                                th { "{tr(\"status\")}" }
                                                th { "{tr(\"actions\")}" }
                                            }
                                        }
                                        tbody {
                                            for sale in items.iter().cloned() {
                                                {
                                                    let id = sale.id;
                                                    rsx! {
                                                        tr { key: "{sale.id}",
                                                            td { dir: "ltr", "{sale.receipt_no}" }
                                                            td { dir: "ltr", "{format_datetime(sale.created_at)}" }
                                                            td { "{sale.cashier_name}" }
                                                            td {
                                                                Badge {
                                                                    label: tr(sale.payment_method.label_key()),
                                                                    tone: Some(
                                                                        match sale.payment_method {
                                                                            PaymentMethod::Cash => "success",
                                                                            PaymentMethod::Card => "info",
                                                                            PaymentMethod::Credit => "warning",
                                                                        }
                                                                            .to_string(),
                                                                    ),
                                                                }
                                                            }
                                                            td { dir: "ltr", "{crate::domain::money::format_minor(sale.total_minor)} {symbol}" }
                                                            td {
                                                                Badge {
                                                                    label: tr(status_key(sale.status)).to_string(),
                                                                    tone: Some(status_tone(sale.status).to_string()),
                                                                }
                                                            }
                                                            td {
                                                                Link {
                                                                    to: Route::SaleDetailPage { id },
                                                                    class: "btn btn-secondary btn-sm",
                                                                    "{tr(\"view\")}"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn SaleDetailPage(sale_id: i64) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();

    let sale = use_resource(move || async move {
        let db = services().db.clone();
        let actor = state.actor();
        tokio::task::spawn_blocking(move || match actor {
            Some(actor) => reports::sale_detail(&actor, &db, sale_id),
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

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("sale_detail").to_string(),
                subtitle: Some(format!("#{sale_id}")),
                actions: rsx! {
                    Link { to: Route::Sales {}, class: "btn btn-ghost", "{tr(\"back_to_list\")}" }
                },
            }
            match sale() {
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
                Some(Ok(detail)) => rsx! {
                    SaleDetailView { detail: detail.clone(), symbol: symbol.clone() }
                },
            }
        }
    }
}

#[component]
fn SaleDetailView(detail: SaleDetail, symbol: String) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let sale = detail.sale.clone();
    rsx! {
        div { class: "detail-grid",
            SectionCard {
                title: tr("sale_detail").to_string(),
                subtitle: Some(sale.receipt_no.clone()),
                actions: rsx! {
                    button {
                        class: "btn btn-secondary btn-sm",
                        r#type: "button",
                        onclick: move |_| {
                            crate::platform::print::print();
                        },
                        "{tr(\"print_receipt\")}"
                    }
                },
                div { class: "sale-facts",
                    div {
                        span { "{tr(\"date_time\")}" }
                        strong { dir: "ltr", "{format_datetime(sale.created_at)}" }
                    }
                    div {
                        span { "{tr(\"user\")}" }
                        strong { "{sale.cashier_name}" }
                    }
                    div {
                        span { "{tr(\"payment_method\")}" }
                        strong { "{tr(sale.payment_method.label_key())}" }
                    }
                    div {
                        span { "{tr(\"subtotal\")}" }
                        strong { dir: "ltr",
                            "{crate::domain::money::format_minor(sale.gross_subtotal_minor())}"
                        }
                    }
                    div {
                        span { "{tr(\"discount\")}" }
                        strong { dir: "ltr",
                            "{crate::domain::money::format_minor(sale.discount_total_minor)}"
                        }
                    }
                    if sale.offer_discount_minor > 0 {
                        div {
                            span { "{tr(\"offer_discount\")}" }
                            strong { dir: "ltr", "-{crate::domain::money::format_minor(sale.offer_discount_minor)}" }
                        }
                    }
                    if let Some(note) = &sale.offer_note {
                        div {
                            span { "{tr(\"note\")}" }
                            strong { "{note}" }
                        }
                    }
                    div {
                        span { "{tr(\"tax\")}" }
                        strong { dir: "ltr", "{crate::domain::money::format_minor(sale.tax_total_minor)}" }
                    }
                    div {
                        span { "{tr(\"total\")}" }
                        strong { dir: "ltr",
                            "{crate::domain::money::format_minor(sale.total_minor)} {symbol}"
                        }
                    }
                    div {
                        span { "{tr(\"status\")}" }
                        Badge {
                            label: tr(status_key(sale.status)).to_string(),
                            tone: Some(status_tone(sale.status).to_string()),
                        }
                    }
                }
            }

            SectionCard { title: tr("return_items").to_string(),
                div { class: "table-wrap",
                    table { class: "data-table compact",
                        thead {
                            tr {
                                th { "{tr(\"product_name\")}" }
                                th { "{tr(\"sold_qty\")}" }
                                th { "{tr(\"returnable\")}" }
                                th { "{tr(\"refund_amount\")}" }
                                th { "{tr(\"line_total\")}" }
                            }
                        }
                        tbody {
                            for item in detail.items.iter() {
                                tr { key: "{item.id}",
                                    td {
                                        strong { "{item.name_snapshot}" }
                                        div { class: "muted small", dir: "ltr", "{item.sku_snapshot}" }
                                    }
                                    td { dir: "ltr", "{item.quantity}" }
                                    td { dir: "ltr", "{item.remaining_quantity()}" }
                                    td { dir: "ltr",
                                        "{crate::domain::money::format_minor(item.refunded_amount_minor)}"
                                    }
                                    td { dir: "ltr",
                                        "{crate::domain::money::format_minor(item.final_amount_minor)}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        SectionCard { title: tr("receipt_preview").to_string(),
            div { class: "receipt-preview-wrap",
                ReceiptView { data: ReceiptData::Sale(detail), print_area: true }
            }
        }
    }
}
