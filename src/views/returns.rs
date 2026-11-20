use std::collections::HashMap;

use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::receipt::{ReceiptData, ReceiptModal, ReceiptView};
use crate::components::ui::{
    Badge, EmptyState, FieldError, Modal, MoneyText, PageHeader, SectionCard, Spinner,
};
use crate::data::returns::ReturnFilter;
use crate::domain::returns::{
    calculate_refund, ManagerCredentials, ReturnDetail, ReturnEligibility, ReturnRequest,
};
use crate::domain::sale::{PaymentMethod, Sale, SaleDetail, SaleStatus};
use crate::platform::clock::format_datetime;
use crate::services::{returns, services};

fn status_key(status: SaleStatus) -> &'static str {
    match status {
        SaleStatus::Completed => "sale_status.completed",
        SaleStatus::PartiallyRefunded => "sale_status.partially_refunded",
        SaleStatus::FullyRefunded => "sale_status.fully_refunded",
    }
}

fn status_tone(status: SaleStatus) -> &'static str {
    match status {
        SaleStatus::Completed => "neutral",
        SaleStatus::PartiallyRefunded => "warning",
        SaleStatus::FullyRefunded => "danger",
    }
}

fn payment_label(lang: crate::i18n::Language, method: PaymentMethod) -> String {
    match method {
        PaymentMethod::Cash => crate::i18n::t(lang, "cash"),
        PaymentMethod::Card => crate::i18n::t(lang, "card"),
    }
}

fn set_quantity(quantities: &mut HashMap<i64, i64>, id: i64, value: i64) {
    quantities.insert(id, value.max(0));
}

fn lookup_by_receipt(
    actor: &crate::domain::user::Actor,
    state: &AppState,
    receipt_no: &str,
) -> Result<(SaleDetail, ReturnEligibility), crate::domain::errors::AppError> {
    let settings = state.settings.read().clone();
    let db = &services().db;
    let detail = returns::lookup_by_receipt(db, receipt_no.trim())?;
    let eligibility = returns::eligibility(actor, db, detail.sale.id, &settings, false)?;
    Ok((detail, eligibility))
}

fn lookup_sale(
    actor: &crate::domain::user::Actor,
    state: &AppState,
    sale_id: i64,
    receiptless: bool,
) -> Result<(SaleDetail, ReturnEligibility), crate::domain::errors::AppError> {
    let settings = state.settings.read().clone();
    let db = &services().db;
    let detail = returns::admin_find_sale(actor, db, sale_id)?;
    let eligibility = returns::eligibility(actor, db, sale_id, &settings, receiptless)?;
    Ok((detail, eligibility))
}

#[component]
pub fn CashierReturnsPage() -> Element {
    rsx! { ReturnWorkspace { admin_tools: false, on_done: move |_| {} } }
}

#[component]
pub fn AdminReturnsPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let mut tick = use_signal(|| 0u32);
    let tr = move |key: &str| crate::i18n::t(lang, key);
    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("nav.returns").to_string(),
                subtitle: Some(tr("returns_settings").to_string()),
            }
            ReturnWorkspace { admin_tools: true, on_done: move |_| tick += 1 }
            ReturnsAdminList { refresh: tick }
        }
    }
}

#[component]
fn ReturnWorkspace(admin_tools: bool, on_done: EventHandler<()>) -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let settings = state.settings.read().clone();
    let is_admin = state.is_admin();
    let cashier_returns_enabled = is_admin || settings.allow_cashier_returns;
    let require_receipt = settings.require_receipt_for_cashier_return && !is_admin;

    let mut receipt_no = use_signal(String::new);
    let mut receiptless = use_signal(|| false);
    let mut sale = use_signal(|| Option::<SaleDetail>::None);
    let mut eligibility = use_signal(|| Option::<ReturnEligibility>::None);
    let mut quantities = use_signal(HashMap::<i64, i64>::new);
    let mut reason = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut manager_username = use_signal(String::new);
    let mut manager_password = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);
    let mut busy = use_signal(|| false);
    let mut receipt = use_signal(|| Option::<ReturnDetail>::None);
    let mut search = use_signal(String::new);
    let mut search_results = use_signal(Vec::<Sale>::new);
    let mut searching = use_signal(|| false);
    let mut show_search = use_signal(|| false);

    let current_eligibility = eligibility.read().clone();
    let current_sale = sale.read().clone();

    let selected_total = current_eligibility
        .as_ref()
        .map(|elig| {
            let quantities = quantities.read();
            elig.lines
                .iter()
                .map(|line| {
                    let qty = quantities.get(&line.sale_item_id).copied().unwrap_or(0);
                    calculate_refund(line.remaining_amount_minor, line.remaining_quantity, qty)
                })
                .sum::<i64>()
        })
        .unwrap_or(0);

    let over_threshold = settings.refund_admin_threshold_minor > 0
        && selected_total > settings.refund_admin_threshold_minor;
    let needs_approval = current_eligibility
        .as_ref()
        .map(|elig| !is_admin && (elig.requires_approval || over_threshold))
        .unwrap_or(false);

    let mut clear_form = move || {
        sale.set(None);
        eligibility.set(None);
        quantities.set(HashMap::new());
        reason.set(String::new());
        note.set(String::new());
        manager_username.set(String::new());
        manager_password.set(String::new());
        receipt_no.set(String::new());
        search.set(String::new());
        search_results.set(Vec::new());
        show_search.set(false);
    };

    let mut load_receipt = move || {
        if !cashier_returns_enabled {
            error.set(Some(tr("error.cashier_returns_disabled").to_string()));
            return;
        }
        let Some(actor) = state.actor() else {
            error.set(Some(tr("login_required").to_string()));
            return;
        };
        let value = receipt_no.read().trim().to_string();
        if value.is_empty() {
            error.set(Some(tr("required").to_string()));
            return;
        }
        match lookup_by_receipt(&actor, &state, &value) {
            Ok((detail, elig)) => {
                let defaults = elig
                    .lines
                    .iter()
                    .map(|line| (line.sale_item_id, 0))
                    .collect::<HashMap<_, _>>();
                quantities.set(defaults);
                sale.set(Some(detail));
                eligibility.set(Some(elig));
                reason.set(String::new());
                note.set(String::new());
                manager_username.set(String::new());
                manager_password.set(String::new());
                error.set(None);
            }
            Err(failure) => {
                sale.set(None);
                eligibility.set(None);
                error.set(Some(tr(&failure.key).to_string()));
            }
        }
    };

    let mut run_search = move || {
        let Some(actor) = state.actor() else {
            error.set(Some(tr("login_required").to_string()));
            return;
        };
        let value = search.read().trim().to_string();
        if value.is_empty() {
            search_results.set(Vec::new());
            return;
        }
        searching.set(true);
        match returns::admin_search_sales(&actor, &services().db, &value) {
            Ok(list) => {
                if list.is_empty() {
                    error.set(Some(tr("no_results").to_string()));
                } else {
                    error.set(None);
                }
                search_results.set(list);
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
        searching.set(false);
    };

    let mut pick_sale = move |sale_id: i64| {
        let Some(actor) = state.actor() else {
            error.set(Some(tr("login_required").to_string()));
            return;
        };
        match lookup_sale(&actor, &state, sale_id, *receiptless.read()) {
            Ok((detail, elig)) => {
                let defaults = elig
                    .lines
                    .iter()
                    .map(|line| (line.sale_item_id, 0))
                    .collect::<HashMap<_, _>>();
                quantities.set(defaults);
                sale.set(Some(detail));
                eligibility.set(Some(elig));
                reason.set(String::new());
                note.set(String::new());
                manager_username.set(String::new());
                manager_password.set(String::new());
                show_search.set(false);
                error.set(None);
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let mut submit = move || {
        if *busy.read() {
            return;
        }
        let Some(actor) = state.actor() else {
            error.set(Some(tr("login_required").to_string()));
            return;
        };
        let Some(elig) = eligibility.read().clone() else {
            error.set(Some(tr("find_sale").to_string()));
            return;
        };
        let reason_value = reason.read().trim().to_string();
        if reason_value.is_empty() {
            error.set(Some(tr("error.reason_required").to_string()));
            return;
        }
        let selected = elig
            .lines
            .iter()
            .filter_map(|line| {
                let qty = quantities
                    .read()
                    .get(&line.sale_item_id)
                    .copied()
                    .unwrap_or(0);
                if qty > 0 {
                    Some((line.sale_item_id, qty.min(line.remaining_quantity)))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        if selected.is_empty() {
            error.set(Some(tr("select_items").to_string()));
            return;
        }
        let approval = if needs_approval {
            let username = manager_username.read().trim().to_string();
            let password = manager_password.read().clone();
            if username.is_empty() || password.is_empty() {
                error.set(Some(tr("manager_required").to_string()));
                return;
            }
            Some(ManagerCredentials { username, password })
        } else {
            None
        };
        let request = ReturnRequest {
            sale_id: elig.sale_id,
            receipt_no: sale
                .read()
                .as_ref()
                .map(|detail| detail.sale.receipt_no.clone()),
            items: selected,
            reason: reason_value,
            note: {
                let value = note.read().trim().to_string();
                if value.is_empty() {
                    None
                } else {
                    Some(value)
                }
            },
            receiptless: *receiptless.read(),
            approval,
        };
        busy.set(true);
        error.set(None);
        let result = returns::create_return(
            &actor,
            &services().db,
            services().hasher.as_ref(),
            &settings,
            &request,
        );
        busy.set(false);
        match result {
            Ok(detail) => {
                state.ok("return_saved");
                receipt.set(Some(detail));
                sale.set(None);
                eligibility.set(None);
                quantities.set(HashMap::new());
                reason.set(String::new());
                note.set(String::new());
                manager_username.set(String::new());
                manager_password.set(String::new());
                receipt_no.set(String::new());
                search.set(String::new());
                search_results.set(Vec::new());
                show_search.set(false);
                on_done.call(());
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let receipt_for_modal = receipt.read().clone();
    rsx! {
        SectionCard {
            title: tr("return_lookup").to_string(),
            subtitle: Some(tr("receipt_lookup_hint").to_string()),
            div { class: "return-lookup",
                div { class: "row gap-sm",
                    label { class: "field grow",
                        span { "{tr(\"receipt_number\")}" }
                        input {
                            r#type: "text",
                            dir: "ltr",
                            placeholder: "INV-YYYYMMDD-0001",
                            value: "{receipt_no}",
                            autocomplete: "off",
                            oninput: move |event| receipt_no.set(event.value()),
                            onkeydown: move |event: KeyboardEvent| {
                                if event.key() == Key::Enter {
                                    event.prevent_default();
                                    load_receipt();
                                }
                            },
                        }
                    }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| load_receipt(),
                        "{tr(\"find_sale\")}"
                    }
                }
                if admin_tools {
                    div { class: "row gap-md wrap",
                        label { class: "check-row",
                            input {
                                r#type: "checkbox",
                                checked: *receiptless.read(),
                                onchange: move |event| {
                                    receiptless.set(event.checked());
                                    sale.set(None);
                                    eligibility.set(None);
                                },
                            }
                            span { "{tr(\"receiptless_return\")}" }
                        }
                        button {
                            class: "btn btn-secondary",
                            r#type: "button",
                            onclick: move |_| show_search.toggle(),
                            "{tr(\"search_sales\")}"
                        }
                    }
                } else if require_receipt {
                    p { class: "muted small", "{tr(\"receipt_required\")}" }
                }
                FieldError { message: error.read().clone() }
            }
        }

        if *show_search.read() && admin_tools {
            SectionCard {
                title: tr("select_sale").to_string(),
                subtitle: Some(tr("search_sales").to_string()),
                div { class: "row gap-sm",
                    input {
                        r#type: "text",
                        class: "grow",
                        placeholder: "{tr(\"search_sales\")}",
                        value: "{search}",
                        oninput: move |event| search.set(event.value()),
                        onkeydown: move |event: KeyboardEvent| {
                            if event.key() == Key::Enter {
                                event.prevent_default();
                                run_search();
                            }
                        },
                    }
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        disabled: *searching.read(),
                        onclick: move |_| run_search(),
                        "{tr(\"search\")}"
                    }
                }
                if *searching.read() {
                    Spinner { label: Some(tr("loading").to_string()) }
                } else if search_results.read().is_empty() {
                    EmptyState {
                        title: tr("no_sales").to_string(),
                        hint: Some(tr("search_sales").to_string()),
                        icon: Some("⌕".to_string()),
                    }
                } else {
                    div { class: "table-wrap",
                        table { class: "data-table",
                            thead {
                                tr {
                                    th { "{tr(\"receipt_no\")}" }
                                    th { "{tr(\"date_time\")}" }
                                    th { "{tr(\"cashier\")}" }
                                    th { "{tr(\"total\")}" }
                                    th { "{tr(\"status\")}" }
                                    th { "{tr(\"actions\")}" }
                                }
                            }
                            tbody {
                                for item in search_results.read().iter().cloned() {
                                    {
                                        let sale_id = item.id;
                                        rsx! {
                                            tr { key: "{item.id}",
                                                td { dir: "ltr", "{item.receipt_no}" }
                                                td { dir: "ltr", "{format_datetime(item.created_at)}" }
                                                td { "{item.cashier_name}" }
                                                td { dir: "ltr", "{crate::domain::money::format_minor(item.total_minor)}" }
                                                td {
                                                    Badge {
                                                        label: tr(status_key(item.status)).to_string(),
                                                        tone: Some(status_tone(item.status).to_string()),
                                                    }
                                                }
                                                td {
                                                    button {
                                                        class: "btn btn-secondary btn-sm",
                                                        r#type: "button",
                                                        onclick: move |_| pick_sale(sale_id),
                                                        "{tr(\"select\")}"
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

        if let Some(detail) = current_sale.clone() {
            SectionCard {
                title: tr("sale_detail").to_string(),
                subtitle: Some(detail.sale.receipt_no.clone()),
                actions: rsx! {
                    Badge {
                        label: tr(status_key(detail.sale.status)).to_string(),
                        tone: Some(status_tone(detail.sale.status).to_string()),
                    }
                },
                div { class: "sale-facts",
                    div { span { "{tr(\"date_time\")}" } strong { dir: "ltr", "{format_datetime(detail.sale.created_at)}" } }
                    div { span { "{tr(\"cashier\")}" } strong { "{detail.sale.cashier_name}" } }
                    div { span { "{tr(\"payment_method\")}" } strong { "{payment_label(lang, detail.sale.payment_method)}" } }
                    div { span { "{tr(\"total\")}" } strong { dir: "ltr", "{crate::domain::money::format_minor(detail.sale.total_minor)}" } }
                    if let Some(deadline) = detail.sale.return_deadline_at {
                        div { span { "{tr(\"return_window\")}" } strong { dir: "ltr", "{format_datetime(deadline)}" } }
                    }
                }
            }
        }

        if let Some(elig) = current_eligibility.clone() {
            SectionCard {
                title: tr("return_items").to_string(),
                subtitle: Some(tr("select_items").to_string()),
                if elig.is_receiptless {
                    div { class: "callout warning", "{tr(\"receiptless_return\")}" }
                }
                if elig.is_late {
                    div { class: "callout warning", "{tr(\"late_return\")}" }
                }
                if elig.lines.is_empty() {
                    EmptyState { title: tr("no_returnable_items").to_string() }
                } else {
                    div { class: "table-wrap",
                        table { class: "data-table",
                            thead {
                                tr {
                                    th { "{tr(\"product_name\")}" }
                                    th { "{tr(\"sold_qty\")}" }
                                    th { "{tr(\"returnable\")}" }
                                    th { "{tr(\"refund_amount\")}" }
                                    th { "{tr(\"return_qty\")}" }
                                }
                            }
                            tbody {
                                for line in elig.lines.iter() {
                                    {
                                        let line_id = line.sale_item_id;
                                        let remaining = line.remaining_quantity;
                                        let qty = quantities.read().get(&line_id).copied().unwrap_or(0);
                                        let refund = calculate_refund(
                                            line.remaining_amount_minor,
                                            line.remaining_quantity,
                                            qty,
                                        );
                                        rsx! {
                                            tr { key: "{line_id}",
                                                td {
                                                    strong { "{line.name}" }
                                                    div { class: "muted small", "{line.unit}" }
                                                }
                                                td { dir: "ltr", "{line.sold_quantity}" }
                                                td { dir: "ltr", "{remaining}" }
                                                td { dir: "ltr", "{crate::domain::money::format_minor(refund)}" }
                                                td {
                                                    div { class: "qty-stepper",
                                                        button {
                                                            class: "qty-btn",
                                                            r#type: "button",
                                                            onclick: move |_| {
                                                                quantities.with_mut(|map| {
                                                                    let current = map.get(&line_id).copied().unwrap_or(0);
                                                                    set_quantity(map, line_id, current - 1);
                                                                });
                                                            },
                                                            "−"
                                                        }
                                                        input {
                                                            r#type: "number",
                                                            min: "0",
                                                            max: "{remaining}",
                                                            class: "qty-input",
                                                            dir: "ltr",
                                                            value: "{qty}",
                                                            oninput: move |event| {
                                                                let value = event.value().parse::<i64>().unwrap_or(0);
                                                                let value = value.clamp(0, remaining);
                                                                quantities.with_mut(|map| set_quantity(map, line_id, value));
                                                            },
                                                        }
                                                        button {
                                                            class: "qty-btn",
                                                            r#type: "button",
                                                            onclick: move |_| {
                                                                quantities.with_mut(|map| {
                                                                    let current = map.get(&line_id).copied().unwrap_or(0);
                                                                    set_quantity(map, line_id, current + 1);
                                                                });
                                                            },
                                                            "+"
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

                div { class: "return-form-grid",
                    label { class: "field",
                        span { "{tr(\"return_reason\")} *" }
                        input {
                            r#type: "text",
                            value: "{reason}",
                            oninput: move |event| reason.set(event.value()),
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"note\")} ({tr(\"optional\")})" }
                        input {
                            r#type: "text",
                            value: "{note}",
                            oninput: move |event| note.set(event.value()),
                        }
                    }
                }

                if needs_approval {
                    div { class: "callout warning",
                        strong { "{tr(\"manager_approval\")}" }
                        p { class: "muted small", "{tr(\"manager_override_hint\")}" }
                        if elig.is_late {
                            span { class: "tag", "{tr(\"late\")}" }
                        }
                        if over_threshold {
                            span { class: "tag", "{tr(\"threshold\")}" }
                        }
                        div { class: "return-form-grid",
                            label { class: "field",
                                span { "{tr(\"admin_username\")}" }
                                input {
                                    r#type: "text",
                                    autocomplete: "off",
                                    value: "{manager_username}",
                                    oninput: move |event| manager_username.set(event.value()),
                                }
                            }
                            label { class: "field",
                                span { "{tr(\"admin_password\")}" }
                                input {
                                    r#type: "password",
                                    autocomplete: "off",
                                    value: "{manager_password}",
                                    oninput: move |event| manager_password.set(event.value()),
                                }
                            }
                        }
                    }
                }

                div { class: "return-footer",
                    div { class: "return-total",
                        span { "{tr(\"refund_total\")}" }
                        MoneyText { minor: selected_total, symbol: symbol.clone() }
                    }
                    div { class: "row gap-sm",
                        button {
                            class: "btn btn-ghost",
                            r#type: "button",
                            onclick: move |_| clear_form(),
                            "{tr(\"cancel\")}"
                        }
                        button {
                            class: "btn btn-primary btn-lg",
                            r#type: "button",
                            disabled: *busy.read() || selected_total <= 0,
                            onclick: move |_| submit(),
                            if *busy.read() { "{tr(\"loading\")}" } else { "{tr(\"process_return\")}" }
                        }
                    }
                }
                p { class: "muted small", "{tr(\"card_refund_note\")}" }
            }
        }

        if let Some(detail) = receipt_for_modal {
            ReceiptModal {
                data: ReceiptData::Refund(detail),
                on_close: move |_| receipt.set(None),
            }
        }
    }
}

#[component]
fn ReturnsAdminList(refresh: Signal<u32>) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let mut from_input = use_signal(String::new);
    let mut to_input = use_signal(String::new);
    let mut applied = use_signal(|| (String::new(), String::new()));
    let mut selected = use_signal(|| Option::<ReturnDetail>::None);
    let mut error = use_signal(|| Option::<String>::None);

    let list = use_resource(move || {
        let _refresh = refresh();
        let applied = applied.read().clone();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                let from = if applied.0.trim().is_empty() {
                    None
                } else {
                    Some(crate::platform::clock::parse_date_start(&applied.0)?)
                };
                let to = if applied.1.trim().is_empty() {
                    None
                } else {
                    Some(crate::platform::clock::parse_date_end(&applied.1)?)
                };
                let filter = ReturnFilter {
                    from,
                    to,
                    shift_id: None,
                    cashier_id: None,
                    product_id: None,
                    limit: 200,
                };
                returns::list(&actor, &db, &filter)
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
        applied.set((from_input.read().clone(), to_input.read().clone()));
    };
    let mut clear_filters = move || {
        from_input.set(String::new());
        to_input.set(String::new());
        applied.set((String::new(), String::new()));
    };
    let mut open_detail = move |id: i64| {
        let Some(actor) = state.actor() else {
            return;
        };
        match returns::detail(&actor, &services().db, id) {
            Ok(detail) => {
                error.set(None);
                selected.set(Some(detail));
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let selected_detail = selected.read().clone();
    rsx! {
        SectionCard {
            title: tr("returns_report").to_string(),
            subtitle: Some(tr("returns_list").to_string()),
            actions: rsx! {
                button {
                    class: "btn btn-secondary btn-sm",
                    r#type: "button",
                    onclick: move |_| clear_filters(),
                    "{tr(\"clear_filters\")}"
                }
            },
            div { class: "filter-row",
                label { class: "field",
                    span { "{tr(\"from\")}" }
                    input {
                        r#type: "date",
                        dir: "ltr",
                        value: "{from_input}",
                        oninput: move |event| from_input.set(event.value()),
                    }
                }
                label { class: "field",
                    span { "{tr(\"to\")}" }
                    input {
                        r#type: "date",
                        dir: "ltr",
                        value: "{to_input}",
                        oninput: move |event| to_input.set(event.value()),
                    }
                }
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    onclick: move |_| apply(),
                    "{tr(\"apply\")}"
                }
            }
            FieldError { message: error.read().clone() }
            match list() {
                None => rsx! { Spinner { label: Some(tr("loading").to_string()) } },
                Some(Err(failure)) => rsx! {
                    EmptyState { title: tr(&failure.key).to_string(), hint: failure.detail.clone() }
                },
                Some(Ok(items)) => {
                    if items.is_empty() {
                        rsx! {
                            EmptyState {
                                title: tr("no_returns").to_string(),
                                hint: Some(tr("no_data").to_string()),
                                icon: Some("↩".to_string()),
                            }
                        }
                    } else {
                        rsx! {
                            div { class: "table-wrap",
                                table { class: "data-table",
                                    thead {
                                        tr {
                                            th { "{tr(\"receipt_no\")}" }
                                            th { "{tr(\"original_receipt\")}" }
                                            th { "{tr(\"date_time\")}" }
                                            th { "{tr(\"cashier\")}" }
                                            th { "{tr(\"reason\")}" }
                                            th { "{tr(\"refund_total\")}" }
                                            th { "{tr(\"payment_method\")}" }
                                            th { "{tr(\"approval_reason\")}" }
                                            th { "{tr(\"actions\")}" }
                                        }
                                    }
                                    tbody {
                                        for item in items.iter().cloned() {
                                            {
                                                let id = item.id;
                                                rsx! {
                                                    tr { key: "{item.id}",
                                                        td { dir: "ltr", "{item.return_no}" }
                                                        td { dir: "ltr", "{item.sale_receipt_no}" }
                                                        td { dir: "ltr", "{format_datetime(item.created_at)}" }
                                                        td { "{item.processed_by_name}" }
                                                        td { class: "truncate", "{item.reason}" }
                                                        td { dir: "ltr", "{crate::domain::money::format_minor(item.total_minor)}" }
                                                        td {
                                                            Badge {
                                                                label: payment_label(lang, item.payment_method),
                                                                tone: Some(if item.payment_method == PaymentMethod::Cash { "success".to_string() } else { "info".to_string() }),
                                                            }
                                                        }
                                                        td {
                                                            if let Some(approved) = &item.approved_by_name {
                                                                span { "{approved}" }
                                                                if let Some(reason) = &item.approval_reason {
                                                                    div { class: "muted small", "{reason}" }
                                                                }
                                                            } else {
                                                                span { class: "muted", "—" }
                                                            }
                                                        }
                                                        td {
                                                            button {
                                                                class: "btn btn-secondary btn-sm",
                                                                r#type: "button",
                                                                onclick: move |_| open_detail(id),
                                                                "{tr(\"details\")}"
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

        if let Some(detail) = selected_detail {
            Modal {
                title: tr("return_details").to_string(),
                wide: true,
                on_close: move |_| selected.set(None),
                footer: rsx! {
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        onclick: move |_| selected.set(None),
                        "{tr(\"close\")}"
                    }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| {
                            let _ = document::eval("window.print();");
                        },
                        "{tr(\"print_receipt\")}"
                    }
                },
                div { class: "receipt-detail-meta",
                    div { span { "{tr(\"return_details\")}" } strong { dir: "ltr", "{detail.ret.return_no}" } }
                    div { span { "{tr(\"original_receipt\")}" } strong { dir: "ltr", "{detail.ret.sale_receipt_no}" } }
                    div { span { "{tr(\"cashier\")}" } strong { "{detail.ret.processed_by_name}" } }
                    if let Some(approved) = &detail.ret.approved_by_name {
                        div { span { "{tr(\"manager_approval\")}" } strong { "{approved}" } }
                    }
                    div { span { "{tr(\"refund_total\")}" } strong { dir: "ltr", "{crate::domain::money::format_minor(detail.ret.total_minor)} {symbol}" } }
                }
                ReceiptView { data: ReceiptData::Refund(detail), print_area: true }
            }
        }
    }
}
