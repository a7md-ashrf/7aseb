use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::receipt::ReceiptWatermark;
use crate::components::ui::{
    ConfirmDialog, EmptyState, FieldError, PageHeader, SectionCard, Spinner,
};
use crate::domain::debt::{DebtLedgerEntry, DebtSummary};
use crate::domain::money::format_minor;
use crate::platform::clock::format_datetime;
use crate::routes::Route;
use crate::services::{debts, services};

#[component]
pub fn CustomersPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let mut query = use_signal(String::new);
    let mut applied = use_signal(String::new);
    let mut refresh = use_signal(|| 0u32);
    let mut new_name = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);

    let rows = use_resource(move || {
        let _ = refresh();
        let query = applied.read().clone();
        async move {
            let actor = state.actor();
            let db = services().db.clone();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                debts::customers_with_balance(&actor, &db, &query)
            })
            .await
            .unwrap_or_else(|failure| {
                Err(crate::domain::errors::err_detail(
                    "error.database",
                    failure.to_string(),
                ))
            })
        }
    });

    let mut create = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let name = new_name.read().clone();
        match debts::create_customer(&actor, &services().db, &name, None) {
            Ok(_) => {
                new_name.set(String::new());
                error.set(None);
                refresh += 1;
            }
            Err(failure) => error.set(Some(tr(&failure.key))),
        }
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("debt_customers"),
                subtitle: Some(tr("debt_outstanding")),
            }
            SectionCard { title: tr("debt_customers").to_string(),
                div { class: "stack",
                    div { class: "row gap-sm", style: "align-items: flex-end",
                        label { class: "field grow",
                            span { "{tr(\"search\")}" }
                            input {
                                r#type: "text",
                                value: "{query}",
                                oninput: move |event| query.set(event.value()),
                                onkeydown: move |event: KeyboardEvent| {
                                    if event.key() == Key::Enter {
                                        applied.set(query.read().clone());
                                    }
                                },
                            }
                        }
                        button {
                            class: "btn btn-secondary",
                            r#type: "button",
                            onclick: move |_| applied.set(query.read().clone()),
                            "{tr(\"search\")}"
                        }
                    }
                    div { class: "row gap-sm", style: "align-items: flex-end",
                        label { class: "field grow",
                            span { "{tr(\"new_customer\")}" }
                            input {
                                r#type: "text",
                                placeholder: "{tr(\"customer\")}",
                                value: "{new_name}",
                                oninput: move |event| new_name.set(event.value()),
                            }
                        }
                        button {
                            class: "btn btn-primary",
                            r#type: "button",
                            onclick: move |_| create(),
                            "{tr(\"new_customer\")}"
                        }
                    }
                }
                FieldError { message: error.read().clone() }
            }
            SectionCard { title: tr("debt_customers").to_string(),
                match rows() {
                    None => rsx! {
                        Spinner { label: Some(tr("loading").to_string()) }
                    },
                    Some(Err(failure)) => rsx! {
                        EmptyState {
                            title: tr(&failure.key).to_string(),
                            icon: Some("alert-circle".to_string()),
                        }
                    },
                    Some(Ok(items)) if items.is_empty() => rsx! {
                        EmptyState { title: tr("no_data").to_string(), icon: Some("users".to_string()) }
                    },
                    Some(Ok(items)) => rsx! {
                        div { class: "table-wrap",
                            table { class: "data-table compact",
                                thead {
                                    tr {
                                        th { "{tr(\"customer\")}" }
                                        th { "{tr(\"debt_outstanding\")}" }
                                        th { "" }
                                    }
                                }
                                tbody {
                                    for (customer, balance) in items {
                                        tr { key: "{customer.id}",
                                            td {
                                                strong { "{customer.name}" }
                                                if customer.linked_user_id.is_some() {
                                                    div { class: "muted small", "{tr(\"system_user\")}" }
                                                }
                                            }
                                            td { dir: "ltr", "{format_minor(balance)} {symbol}" }
                                            td {
                                                Link {
                                                    to: Route::CustomerDetailPage {
                                                        id: customer.id,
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
pub fn CustomerDetailPage(customer_id: i64) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let receipt_width = state.settings.read().receipt_width_mm;
    let is_admin = state.is_admin();
    let mut refresh = use_signal(|| 0u32);
    let mut rename_value = use_signal(String::new);
    let mut merge_target = use_signal(|| Option::<i64>::None);
    let mut confirm_merge = use_signal(|| false);
    let mut error = use_signal(|| Option::<String>::None);
    let navigator = use_navigator();

    let statement = use_resource(move || {
        let _ = refresh();
        async move {
            let actor = state.actor();
            let db = services().db.clone();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Err(crate::domain::errors::AppError::new("login_required"));
                };
                debts::customer_statement(&actor, &db, customer_id)
            })
            .await
            .unwrap_or_else(|failure| {
                Err(crate::domain::errors::err_detail(
                    "error.database",
                    failure.to_string(),
                ))
            })
        }
    });

    use_effect(move || {
        if let Some(Ok((customer, _, _))) = statement() {
            if rename_value.read().is_empty() {
                rename_value.set(customer.name.clone());
            }
        }
    });

    let resolved_id = statement()
        .and_then(|result| result.ok())
        .map(|(customer, _, _)| customer.id)
        .unwrap_or(customer_id);

    let customers = use_resource(move || async move {
        let actor = state.actor();
        let db = services().db.clone();
        tokio::task::spawn_blocking(move || {
            let Some(actor) = actor else {
                return Ok(Vec::new());
            };
            debts::customers_with_balance(&actor, &db, "")
        })
        .await
        .unwrap_or_else(|failure| {
            Err(crate::domain::errors::err_detail(
                "error.database",
                failure.to_string(),
            ))
        })
    });

    let mut rename = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        match debts::rename_customer(&actor, &services().db, resolved_id, &rename_value.read()) {
            Ok(()) => {
                error.set(None);
                refresh += 1;
            }
            Err(failure) => error.set(Some(tr(&failure.key))),
        }
    };

    let mut merge = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(target) = *merge_target.read() else {
            return;
        };
        match debts::merge_customers(&actor, &services().db, resolved_id, target) {
            Ok(_) => {
                error.set(None);
                navigator.push(Route::CustomerDetailPage { id: target });
            }
            Err(failure) => error.set(Some(tr(&failure.key))),
        }
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("customer_statement"),
                actions: rsx! {
                    Link { to: Route::CustomersPage {}, class: "btn btn-secondary", "{tr(\"back\")}" }
                },
            }
            match statement() {
                None => rsx! {
                    Spinner { label: Some(tr("loading").to_string()) }
                },
                Some(Err(failure)) => rsx! {
                    EmptyState {
                        title: tr(&failure.key).to_string(),
                        icon: Some("alert-circle".to_string()),
                    }
                },
                Some(Ok((customer, debt_rows, entries))) => rsx! {
                    div { class: "receipt-print-area", style: "width: {receipt_width}mm",
                        SectionCard { title: customer.name.clone(),
                            div { class: "summary-row",
                                span { "{tr(\"debt_outstanding\")}" }
                                strong { dir: "ltr", "{format_minor(sum_outstanding(&debt_rows))} {symbol}" }
                            }
                        }
                        SectionCard { title: tr("debts").to_string(),
                            div { class: "table-wrap",
                                table { class: "data-table compact",
                                    thead {
                                        tr {
                                            th { "{tr(\"id\")}" }
                                            th { "{tr(\"debt_principal\")}" }
                                            th { "{tr(\"debt_outstanding\")}" }
                                            th { "{tr(\"status\")}" }
                                            th { "{tr(\"due_date\")}" }
                                        }
                                    }
                                    tbody {
                                        for debt in debt_rows.iter() {
                                            DebtLine { key: "{debt.id}", debt: debt.clone() }
                                        }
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
                                        for entry in entries.iter() {
                                            EntryLine { key: "{entry.id}", entry: entry.clone() }
                                        }
                                    }
                                }
                            }
                        }
                        ReceiptWatermark {}
                    }
                    div { class: "row gap-sm",
                        button {
                            class: "btn btn-secondary",
                            r#type: "button",
                            onclick: move |_| crate::platform::print::print(),
                            "{tr(\"print\")}"
                        }
                    }
                    if is_admin {
                        SectionCard { title: tr("customer_management").to_string(),
                            div { class: "form-grid",
                                label { class: "field",
                                    span { "{tr(\"rename\")}" }
                                    input {
                                        r#type: "text",
                                        value: "{rename_value}",
                                        oninput: move |event| rename_value.set(event.value()),
                                    }
                                }
                                button {
                                    class: "btn btn-secondary",
                                    r#type: "button",
                                    onclick: move |_| rename(),
                                    "{tr(\"save\")}"
                                }
                                label { class: "field",
                                    span { "{tr(\"merge_into\")}" }
                                    select {
                                        value: (*merge_target.read()).map(|id| id.to_string()).unwrap_or_default(),
                                        onchange: move |event| merge_target.set(event.value().parse::<i64>().ok()),
                                        option { value: "", "—" }
                                        if let Some(Ok(items)) = customers() {
                                            for (other, _) in items {
                                                if other.id != resolved_id {
                                                    option { key: "{other.id}", value: "{other.id}", "{other.name}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                button {
                                    class: "btn btn-danger",
                                    r#type: "button",
                                    disabled: merge_target.read().is_none(),
                                    onclick: move |_| confirm_merge.set(true),
                                    "{tr(\"merge\")}"
                                }
                            }
                            FieldError { message: error.read().clone() }
                        }
                    }
                },
            }
        }
        if *confirm_merge.read() {
            ConfirmDialog {
                title: tr("merge"),
                message: tr("are_you_sure"),
                confirm_label: tr("merge"),
                danger: true,
                on_confirm: move |_| {
                    confirm_merge.set(false);
                    merge();
                },
                on_cancel: move |_| confirm_merge.set(false),
            }
        }
    }
}

fn sum_outstanding(debts: &[DebtSummary]) -> i64 {
    debts
        .iter()
        .try_fold(0i64, |total, debt| {
            total.checked_add(debt.outstanding_minor)
        })
        .unwrap_or(i64::MAX)
}

#[component]
fn DebtLine(debt: DebtSummary) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let status_key = format!("debt_status.{}", debt.status.as_str());
    let status = crate::i18n::t(lang, &status_key);
    rsx! {
        tr {
            td {
                Link {
                    to: Route::DebtDetailPage {
                        id: debt.id,
                    },
                    "{debt.id}"
                }
            }
            td { dir: "ltr", "{format_minor(debt.principal_minor)}" }
            td { dir: "ltr", "{format_minor(debt.outstanding_minor)}" }
            td { "{status}" }
            td { dir: "ltr", "{debt.due_at.map(format_datetime).unwrap_or_default()}" }
        }
    }
}

#[component]
fn EntryLine(entry: DebtLedgerEntry) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let entry_key = format!("debt_entry.{}", entry.entry_type.as_str());
    let entry_label = crate::i18n::t(lang, &entry_key);
    rsx! {
        tr {
            td { dir: "ltr", "{format_datetime(entry.created_at)}" }
            td { "{entry_label}" }
            td { dir: "ltr", "{format_minor(entry.amount_minor)}" }
            td { dir: "ltr", "{format_minor(entry.balance_after_minor)}" }
            td {
                "{entry.payment_method.map(|method| crate::i18n::t(lang, method.label_key())).unwrap_or_default()}"
            }
        }
    }
}
