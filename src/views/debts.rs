use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::receipt::ReceiptWatermark;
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
    let symbol = state.settings.read().currency_symbol.clone();
    let mut refresh = use_signal(|| 0u32);
    let mut status_filter = use_signal(|| Option::<DebtStatus>::None);
    let mut error = use_signal(|| Option::<String>::None);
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
                        limit: 0,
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
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        disabled: rows().is_none(),
                        onclick: move |_| {
                            if let Some(Ok(items)) = rows() {
                                let contents = crate::services::reports::debts_csv(&items);
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_file_name("debts-report.csv")
                                    .save_file()
                                {
                                    if let Err(failure) = crate::services::reports::write_export(
                                        &path,
                                        &contents,
                                    ) {
                                        error.set(Some(tr(&failure.key).to_string()));
                                    }
                                }
                            }
                        },
                        "{tr(\"export_csv\")}"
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
            FieldError { message: error.read().clone() }
            SectionCard { title: tr("debts"),
                match rows() {
                    None => rsx! {
                        Spinner { label: Some(tr("loading").to_string()) }
                    },
                    Some(Err(error)) => rsx! {
                        EmptyState { title: tr(&error.key).to_string(), icon: Some("alert-circle".to_string()) }
                    },
                    Some(Ok(items)) if items.is_empty() => rsx! {
                        EmptyState { title: tr("no_data").to_string(), icon: Some("wallet".to_string()) }
                    },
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
                                            td {
                                                Link {
                                                    to: Route::CustomerDetailPage {
                                                        id: debt.customer_id,
                                                    },
                                                    "{debt.customer_name}"
                                                }
                                            }
                                            td { dir: "ltr", "{format_minor(debt.principal_minor)} {symbol}" }
                                            td { dir: "ltr",
                                                "{format_minor(debt.principal_minor - debt.outstanding_minor)} {symbol}"
                                            }
                                            td { dir: "ltr", "{format_minor(debt.outstanding_minor)} {symbol}" }
                                            td {
                                                Badge {
                                                    label: status_label(lang, debt.status),
                                                    tone: Some(
                                                        if debt.status == DebtStatus::Settled {
                                                            "success".to_string()
                                                        } else if debt.status == DebtStatus::Partial {
                                                            "warning".to_string()
                                                        } else {
                                                            "info".to_string()
                                                        },
                                                    ),
                                                }
                                            }
                                            td { dir: "ltr", "{debt.due_at.map(format_datetime).unwrap_or_default()}" }
                                            td {
                                                Link {
                                                    to: Route::DebtDetailPage {
                                                        id: debt.id,
                                                    },
                                                    class: "btn btn-ghost btn-sm",
                                                    "{tr(\"details\")}"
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
}

#[component]
pub fn DebtDetailPage(debt_id: i64) -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let receipt_width = state.settings.read().receipt_width_mm;
    let mut refresh = use_signal(|| 0u32);
    let mut payment = use_signal(String::new);
    let mut method = use_signal(|| PaymentMethod::Cash);
    let mut cash_received = use_signal(String::new);
    let mut payment_error = use_signal(|| Option::<String>::None);
    let mut operation_id =
        use_signal(|| format!("debt-payment-{}", crate::platform::clock::now_ms()));
    let mut last_payment = use_signal(|| Option::<(i64, PaymentMethod, i64, i64)>::None);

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
        let Some(amount) =
            crate::domain::money::parse_amount(&payment.read()).map(|value| value.minor())
        else {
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
            Ok(updated) => {
                state.ok("debt_payment_received");
                let paid_at = updated
                    .entries
                    .last()
                    .map(|entry| entry.created_at)
                    .unwrap_or_else(crate::platform::clock::now_ms);
                last_payment.set(Some((
                    amount,
                    payment_method,
                    updated.debt.outstanding_minor,
                    paid_at,
                )));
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
                None => rsx! {
                    Spinner { label: Some(tr("loading").to_string()) }
                },
                Some(Err(error)) => rsx! {
                    EmptyState { title: tr(&error.key).to_string(), icon: Some("alert-circle".to_string()) }
                },
                Some(Ok(data)) => rsx! {
                    SectionCard { title: data.debt.customer_name.clone(),
                        div { class: "row gap-sm wrap", style: "margin-bottom: 12px",
                            Link {
                                to: Route::CustomerDetailPage {
                                    id: data.debt.customer_id,
                                },
                                class: "btn btn-ghost btn-sm",
                                "{tr(\"customer_statement\")}"
                            }
                            Link {
                                to: Route::SaleDetailPage {
                                    id: data.debt.sale_id,
                                },
                                class: "btn btn-ghost btn-sm",
                                "{tr(\"original_receipt\")}"
                            }
                        }
                        div { class: "summary-row",
                            span { "{tr(\"debt_principal\")}" }
                            strong { dir: "ltr", "{format_minor(data.debt.principal_minor)} {symbol}" }
                        }
                        div { class: "summary-row",
                            span { "{tr(\"initial_outstanding\")}" }
                            strong { dir: "ltr", "{format_minor(data.debt.initial_outstanding_minor)} {symbol}" }
                        }
                        div { class: "summary-row",
                            span { "{tr(\"current_outstanding\")}" }
                            strong { dir: "ltr", "{format_minor(data.debt.outstanding_minor)} {symbol}" }
                        }
                        div { class: "summary-row",
                            span { "{tr(\"due_date\")}" }
                            strong { dir: "ltr", "{data.debt.due_at.map(format_datetime).unwrap_or_default()}" }
                        }
                        if let Some(note) = &data.debt.note {
                            div { class: "summary-row",
                                span { "{tr(\"note\")}" }
                                strong { "{note}" }
                            }
                        }
                    }
                    SectionCard { title: tr("debt_payment").to_string(),
                        if data.debt.outstanding_minor > 0 {
                            div { class: "form-grid",
                                label { class: "field",
                                    span { "{tr(\"amount\")}" }
                                    div { class: "row gap-sm",
                                        input {
                                            r#type: "text",
                                            inputmode: "numeric",
                                            dir: "ltr",
                                            value: "{payment}",
                                            oninput: move |event| {
                                                let value = event.value();
                                                cash_received.set(value.clone());
                                                payment.set(value);
                                            },
                                        }
                                        button {
                                            class: "btn btn-secondary",
                                            r#type: "button",
                                            onclick: move |_| {
                                                let full = format_minor(data.debt.outstanding_minor);
                                                cash_received.set(full.clone());
                                                payment.set(full);
                                            },
                                            "{tr(\"pay_full\")}"
                                        }
                                    }
                                    span { class: "hint",
                                        "{tr(\"max_amount\")}: {format_minor(data.debt.outstanding_minor)} {symbol}"
                                    }
                                }
                                label { class: "field",
                                    span { "{tr(\"payment_method\")}" }
                                    select {
                                        value: method.read().as_str(),
                                        onchange: move |event| {
                                            method.set(PaymentMethod::parse(&event.value()).unwrap_or(PaymentMethod::Cash))
                                        },
                                        option { value: "cash", "{tr(\"cash\")}" }
                                        option { value: "card", "{tr(\"card\")}" }
                                    }
                                }
                                if *method.read() == PaymentMethod::Cash {
                                    label { class: "field",
                                        span { "{tr(\"cash_received\")}" }
                                        input {
                                            r#type: "text",
                                            inputmode: "numeric",
                                            dir: "ltr",
                                            value: "{cash_received}",
                                            oninput: move |event| cash_received.set(event.value()),
                                        }
                                    }
                                }
                            }
                            FieldError { message: payment_error.read().clone() }
                            button {
                                class: "btn btn-primary",
                                r#type: "button",
                                onclick: move |_| submit_payment(),
                                "{tr(\"save\")}"
                            }
                        } else {
                            p { class: "muted", "{tr(\"debt_status.settled\")}" }
                        }
                    }
                    if let Some((amount, payment_method, balance, paid_at)) = *last_payment.read() {
                        div { class: "card stack payment-print-card",
                            div { class: "receipt-print-area", style: "width: {receipt_width}mm",
                                h3 { "{tr(\"debt_payment\")}" }
                                div { class: "summary-row",
                                    span { "{tr(\"customer\")}" }
                                    strong { "{data.debt.customer_name}" }
                                }
                                div { class: "summary-row",
                                    span { "{tr(\"amount\")}" }
                                    strong { dir: "ltr", "{format_minor(amount)} {symbol}" }
                                }
                                div { class: "summary-row",
                                    span { "{tr(\"payment_method\")}" }
                                    strong { "{tr(payment_method.label_key())}" }
                                }
                                div { class: "summary-row",
                                    span { "{tr(\"current_outstanding\")}" }
                                    strong { dir: "ltr", "{format_minor(balance)} {symbol}" }
                                }
                                div { class: "summary-row",
                                    span { "{tr(\"date_time\")}" }
                                    strong { dir: "ltr", "{format_datetime(paid_at)}" }
                                }
                                ReceiptWatermark {}
                            }
                            div { class: "row end gap-sm no-print",
                                button {
                                    class: "btn btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| last_payment.set(None),
                                    "{tr(\"close\")}"
                                }
                                button {
                                    class: "btn btn-secondary",
                                    r#type: "button",
                                    onclick: move |_| crate::platform::print::print(),
                                    "{tr(\"print\")}"
                                }
                            }
                        }
                    }
                    SectionCard { title: tr("history").to_string(),
                        div { class: "table-wrap",
                            table { class: "data-table compact",
                                thead {
                                    tr {
                                        th { "{tr(\"date_time\")}" }
                                        th { "{tr(\"type\")}" }
                                        th { "{tr(\"amount\")}" }
                                        th { "{tr(\"balance\")}" }
                                        th { "{tr(\"payment_method\")}" }
                                    }
                                }
                                tbody {
                                    for entry in data.entries {
                                        tr { key: "{entry.id}",
                                            td { dir: "ltr", "{format_datetime(entry.created_at)}" }
                                            td { "{entry_label(lang, entry.entry_type)}" }
                                            td { dir: "ltr", "{format_minor(entry.amount_minor)}" }
                                            td { dir: "ltr", "{format_minor(entry.balance_after_minor)}" }
                                            td {
                                                "{entry.payment_method.map(|method| crate::i18n::t(lang, method.label_key())).unwrap_or_default()}"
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
