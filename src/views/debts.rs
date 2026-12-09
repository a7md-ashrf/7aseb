use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{Badge, EmptyState, FieldError, PageHeader, SectionCard, Spinner};
use crate::domain::debt::{DebtFilter, DebtStatus};
use crate::domain::money::format_minor;
use crate::domain::sale::PaymentMethod;
use crate::platform::clock::format_datetime;
use crate::routes::Route;
use crate::services::{debts, services};

fn status_label(lang: crate::i18n::Language, status: DebtStatus) -> String {
    crate::i18n::t(lang, &format!("debt_status.{}", status.as_str()))
}

fn entry_label(lang: crate::i18n::Language, entry: crate::domain::debt::DebtEntryType) -> String {
    crate::i18n::t(lang, &format!("debt_entry.{}", entry.as_str()))
}

#[component]
pub fn DebtsPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let mut refresh = use_signal(|| 0u32);
    let mut status_filter = use_signal(|| Option::<DebtStatus>::None);
    let status_value = (*status_filter.read())
        .map(|status| status.as_str())
        .unwrap_or_default();

    let rows = use_resource(move || {
        let _ = refresh();
        let status = *status_filter.read();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                debts::list(
                    &actor,
                    &db,
                    &DebtFilter {
                        status,
                        limit: 500,
                        ..DebtFilter::default()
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

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("debts"),
                subtitle: Some(tr("debt_outstanding")),
                actions: rsx! {
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        onclick: move |_| refresh += 1,
                        "{tr(\"refresh\")}"
                    }
                },
            }
            section { class: "card filter-bar",
                label { class: "field",
                    span { "{tr(\"status\")}" }
                    select {
                        value: status_value,
                        onchange: move |event| status_filter.set(DebtStatus::parse(&event.value())),
                        option { value: "", "{tr(\"all\")}" }
                        option { value: "open", "{tr(\"debt_status.open\")}" }
                        option { value: "partial", "{tr(\"debt_status.partial\")}" }
                        option { value: "settled", "{tr(\"debt_status.settled\")}" }
                    }
                }
            }
            SectionCard {
                title: tr("debts"),
                match rows() {
                    None => rsx! { Spinner { label: Some(tr("loading").to_string()) } },
                    Some(Err(error)) => rsx! { EmptyState { title: tr(&error.key).to_string(), icon: Some("alert-circle".to_string()) } },
                    Some(Ok(items)) if items.is_empty() => rsx! { EmptyState { title: tr("no_data").to_string(), icon: Some("wallet".to_string()) } },
                    Some(Ok(items)) => rsx! {
                        div { class: "table-wrap",
                            table { class: "data-table compact",
                                thead {
                                    tr {
                                        th { "{tr(\"customer\")}" }
                                        th { "{tr(\"debt_principal\")}" }
                                        th { "{tr(\"debt_paid\")}" }
                                        th { "{tr(\"debt_outstanding\")}" }
                                        th { "{tr(\"status\")}" }
                                        th { "{tr(\"due_date\")}" }
                                        th { "" }
                                    }
                                }
                                tbody {
                                    for debt in items {
                                        tr { key: "{debt.id}",
                                            td { "{debt.customer_name}" }
                                            td { dir: "ltr", "{format_minor(debt.principal_minor)}" }
                                            td { dir: "ltr", "{format_minor(debt.principal_minor - debt.outstanding_minor)}" }
                                            td { dir: "ltr", "{format_minor(debt.outstanding_minor)}" }
                                            td {
                                                Badge {
                                                    label: status_label(lang, debt.status),
                                                    tone: Some(if debt.status == DebtStatus::Settled { "success".to_string() } else if debt.status == DebtStatus::Partial { "warning".to_string() } else { "info".to_string() }),
                                                }
                                            }
                                            td { dir: "ltr", "{debt.due_at.map(format_datetime).unwrap_or_default()}" }
                                            td {
                                                Link { to: Route::DebtDetailPage { id: debt.id }, class: "btn btn-ghost btn-sm", "{tr(\"details\")}" }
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
}

#[component]
pub fn DebtDetailPage(debt_id: i64) -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let mut refresh = use_signal(|| 0u32);
    let mut payment = use_signal(String::new);
    let mut method = use_signal(|| PaymentMethod::Cash);
    let mut cash_received = use_signal(String::new);
    let mut payment_error = use_signal(|| Option::<String>::None);
    let mut operation_id =
        use_signal(|| format!("debt-payment-{}", crate::platform::clock::now_ms()));

    let detail = use_resource(move || {
        let _ = refresh();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Err(crate::domain::errors::AppError::new("login_required"));
                };
                debts::detail(&actor, &db, debt_id)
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

    let mut submit_payment = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(Ok(data)) = detail() else {
            return;
        };
        let Ok(amount) = payment.read().trim().parse::<i64>() else {
            payment_error.set(Some(tr("error.invalid_amount")));
            return;
        };
        let payment_method = *method.read();
        let received = if payment_method == PaymentMethod::Cash {
            match crate::domain::money::parse_amount(&cash_received.read()) {
                Some(value) => Some(value.minor()),
                None => {
                    payment_error.set(Some(tr("error.invalid_amount")));
                    return;
                }
            }
        } else {
            None
        };
        let operation = operation_id.read().clone();
        match debts::pay(
            &actor,
            &services().db,
            data.debt.id,
            amount,
            payment_method,
            received,
            &operation,
        ) {
            Ok(_) => {
                state.ok("debt_payment_received");
                payment.set(String::new());
                cash_received.set(String::new());
                payment_error.set(None);
                operation_id.set(format!("debt-payment-{}", crate::platform::clock::now_ms()));
                refresh += 1;
            }
            Err(failure) => payment_error.set(Some(tr(&failure.key))),
        }
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("debts"),
                actions: rsx! {
                    Link { to: Route::DebtsPage {}, class: "btn btn-secondary", "{tr(\"back\")}" }
                },
            }
            match detail() {
                None => rsx! { Spinner { label: Some(tr("loading").to_string()) } },
                Some(Err(error)) => rsx! { EmptyState { title: tr(&error.key).to_string(), icon: Some("alert-circle".to_string()) } },
                Some(Ok(data)) => rsx! {
                    SectionCard {
                        title: data.debt.customer_name.clone(),
                        div { class: "summary-row", span { "{tr(\"debt_principal\")}" } strong { dir: "ltr", "{format_minor(data.debt.principal_minor)} {symbol}" } }
                        div { class: "summary-row", span { "{tr(\"initial_outstanding\")}" } strong { dir: "ltr", "{format_minor(data.debt.initial_outstanding_minor)} {symbol}" } }
                        div { class: "summary-row", span { "{tr(\"current_outstanding\")}" } strong { dir: "ltr", "{format_minor(data.debt.outstanding_minor)} {symbol}" } }
                    }
                    SectionCard {
                        title: tr("debt_payment").to_string(),
                        if data.debt.outstanding_minor > 0 {
                            div { class: "form-grid",
                                label { class: "field",
                                    span { "{tr(\"amount\")}" }
                                    input { r#type: "text", inputmode: "decimal", dir: "ltr",
                                        value: "{payment}",
                                        oninput: move |event| payment.set(event.value()),
                                    }
                                }
                                label { class: "field",
                                    span { "{tr(\"payment_method\")}" }
                                    select {
                                        value: method.read().as_str(),
                                        onchange: move |event| method.set(PaymentMethod::parse(&event.value()).unwrap_or(PaymentMethod::Cash)),
                                        option { value: "cash", "{tr(\"cash\")}" }
                                        option { value: "card", "{tr(\"card\")}" }
                                    }
                                }
                                if *method.read() == PaymentMethod::Cash {
                                    label { class: "field",
                                        span { "{tr(\"cash_received\")}" }
                                        input { r#type: "text", inputmode: "decimal", dir: "ltr",
                                            value: "{cash_received}",
                                            oninput: move |event| cash_received.set(event.value()),
                                        }
                                    }
                                }
                            }
                            FieldError { message: payment_error.read().clone() }
                            button { class: "btn btn-primary", r#type: "button", onclick: move |_| submit_payment(), "{tr(\"save\")}" }
                        } else {
                            p { class: "muted", "{tr(\"debt_status.settled\")}" }
                        }
                    }
                    SectionCard {
                        title: tr("history").to_string(),
                        div { class: "table-wrap",
                            table { class: "data-table compact",
                                thead { tr { th { "{tr(\"date_time\")}" } th { "{tr(\"type\")}" } th { "{tr(\"amount\")}" } th { "{tr(\"balance\")}" } th { "{tr(\"payment_method\")}" } } }
                                tbody {
                                    for entry in data.entries {
                                        tr { key: "{entry.id}",
                                            td { dir: "ltr", "{format_datetime(entry.created_at)}" }
                                            td { "{entry_label(lang, entry.entry_type)}" }
                                            td { dir: "ltr", "{format_minor(entry.amount_minor)}" }
                                            td { dir: "ltr", "{format_minor(entry.balance_after_minor)}" }
                                            td { "{entry.payment_method.map(PaymentMethod::as_str).unwrap_or_default()}" }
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
