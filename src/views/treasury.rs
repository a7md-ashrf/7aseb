use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{EmptyState, FieldError, PageHeader, SectionCard, Spinner, StatCard};
use crate::domain::money::format_minor;
use crate::domain::treasury::TreasuryMethod;
use crate::platform::clock::format_datetime;
use crate::services::{services, treasury};

fn entry_label(
    lang: crate::i18n::Language,
    entry: crate::domain::treasury::TreasuryEntryType,
) -> String {
    crate::i18n::t(lang, &format!("treasury_entry.{}", entry.as_str()))
}

#[component]
pub fn TreasurySetupPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let mut cash = use_signal(String::new);
    let mut card = use_signal(String::new);
    let mut bank = use_signal(String::new);
    let mut wallet = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);

    let mut submit = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let mut amounts = Vec::new();
        for (method, value) in [
            (TreasuryMethod::Cash, cash.read().clone()),
            (TreasuryMethod::Card, card.read().clone()),
            (TreasuryMethod::Bank, bank.read().clone()),
            (TreasuryMethod::Wallet, wallet.read().clone()),
        ] {
            let amount = if value.trim().is_empty() {
                0
            } else {
                match crate::domain::money::parse_amount(&value) {
                    Some(money) => money.minor(),
                    None => {
                        error.set(Some(tr("error.invalid_amount")));
                        return;
                    }
                }
            };
            amounts.push((method, amount));
        }
        match treasury::initialize(&actor, &services().db, &amounts) {
            Ok(()) => {
                state.treasury_initialized.set(true);
                error.set(None);
            }
            Err(failure) => error.set(Some(tr(&failure.key))),
        }
    };

    rsx! {
        div { class: "centered-page",
            div { class: "card stack",
                h2 { "{tr(\"treasury\")}" }
                p { class: "muted", "{tr(\"treasury_setup_hint\")}" }
                div { class: "form-grid",
                    label { class: "field", span { "{tr(\"cash\")}" } input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{cash}", oninput: move |event| cash.set(event.value()) } }
                    label { class: "field", span { "{tr(\"card\")}" } input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{card}", oninput: move |event| card.set(event.value()) } }
                    label { class: "field", span { "{tr(\"bank\")}" } input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{bank}", oninput: move |event| bank.set(event.value()) } }
                    label { class: "field", span { "{tr(\"wallet\")}" } input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{wallet}", oninput: move |event| wallet.set(event.value()) } }
                }
                FieldError { message: error.read().clone() }
                button { class: "btn btn-primary", r#type: "button", onclick: move |_| submit(), "{tr(\"save\")}" }
            }
        }
    }
}

#[component]
pub fn TreasuryPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let mut refresh = use_signal(|| 0u32);
    let mut method = use_signal(|| TreasuryMethod::Cash);
    let mut amount = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut deposit = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);

    let summary = use_resource(move || {
        let _ = refresh();
        async move {
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Err(crate::domain::errors::AppError::new("login_required"));
                };
                treasury::summary(&actor, &services().db)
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

    let ledger = use_resource(move || {
        let _ = refresh();
        async move {
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                treasury::ledger(&actor, &services().db, 500)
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

    let mut submit = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(value) = crate::domain::money::parse_amount(&amount.read()) else {
            error.set(Some(tr("error.invalid_amount")));
            return;
        };
        let method_value = *method.read();
        let reason_value = reason.read().clone();
        let result = if *deposit.read() {
            treasury::deposit(
                &actor,
                &services().db,
                method_value,
                value.minor(),
                &reason_value,
            )
        } else {
            treasury::withdraw(
                &actor,
                &services().db,
                method_value,
                value.minor(),
                &reason_value,
            )
        };
        match result {
            Ok(()) => {
                amount.set(String::new());
                reason.set(String::new());
                error.set(None);
                refresh += 1;
            }
            Err(failure) => error.set(Some(tr(&failure.key))),
        }
    };

    rsx! {
        div { class: "page-stack",
            PageHeader { title: tr("treasury"), subtitle: Some(tr("treasury_subtitle")) }
            match summary() {
                None => rsx! { Spinner { label: Some(tr("loading").to_string()) } },
                Some(Err(failure)) => rsx! { EmptyState { title: tr(&failure.key).to_string(), icon: Some("alert-circle".to_string()) } },
                Some(Ok(data)) => rsx! {
                    div { class: "stat-grid",
                        StatCard { label: tr("total").to_string(), value: format_minor(data.total_minor()), hint: Some(symbol.clone()), icon: Some("wallet".to_string()) }
                        for method in TreasuryMethod::ALL {
                            StatCard {
                                key: "{method.as_str()}",
                                label: tr(method.label_key()).to_string(),
                                value: format_minor(data.balance(method)),
                                icon: Some("banknote".to_string()),
                            }
                        }
                    }
                },
            }
            SectionCard {
                title: tr("treasury_change").to_string(),
                div { class: "form-grid",
                    label { class: "field",
                        span { "{tr(\"action\")}" }
                        select {
                            value: if *deposit.read() { "deposit" } else { "withdraw" },
                            onchange: move |event| deposit.set(event.value() == "deposit"),
                            option { value: "deposit", "{tr(\"deposit_action\")}" }
                            option { value: "withdraw", "{tr(\"withdraw_action\")}" }
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"payment_method\")}" }
                        select {
                            value: method.read().as_str(),
                            onchange: move |event| method.set(TreasuryMethod::parse(&event.value()).unwrap_or(TreasuryMethod::Cash)),
                            for item in TreasuryMethod::ALL {
                                option { key: "{item.as_str()}", value: "{item.as_str()}", "{tr(item.label_key())}" }
                            }
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"amount\")}" }
                        input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{amount}", oninput: move |event| amount.set(event.value()) }
                    }
                    label { class: "field",
                        span { "{tr(\"reason\")}" }
                        input { r#type: "text", value: "{reason}", oninput: move |event| reason.set(event.value()) }
                    }
                }
                FieldError { message: error.read().clone() }
                button { class: "btn btn-primary", r#type: "button", onclick: move |_| submit(), "{tr(\"save\")}" }
            }
            SectionCard {
                title: tr("history").to_string(),
                match ledger() {
                    None => rsx! { Spinner { label: Some(tr("loading").to_string()) } },
                    Some(Err(failure)) => rsx! { EmptyState { title: tr(&failure.key).to_string(), icon: Some("alert-circle".to_string()) } },
                    Some(Ok(items)) if items.is_empty() => rsx! { EmptyState { title: tr("no_data").to_string(), icon: Some("clipboard-list".to_string()) } },
                    Some(Ok(items)) => rsx! {
                        div { class: "table-wrap",
                            table { class: "data-table compact",
                                thead { tr { th { "{tr(\"date_time\")}" } th { "{tr(\"payment_method\")}" } th { "{tr(\"type\")}" } th { "{tr(\"amount\")}" } th { "{tr(\"balance\")}" } th { "{tr(\"reason\")}" } } }
                                tbody {
                                    for entry in items {
                                        tr { key: "{entry.id}",
                                            td { dir: "ltr", "{format_datetime(entry.created_at)}" }
                                            td { "{tr(entry.method.label_key())}" }
                                            td { "{entry_label(lang, entry.entry_type)}" }
                                            td { dir: "ltr", "{format_minor(entry.delta_minor)}" }
                                            td { dir: "ltr", "{format_minor(entry.balance_after_minor)}" }
                                            td { "{entry.reason.clone().unwrap_or_default()}" }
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
