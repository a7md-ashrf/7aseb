use std::collections::HashMap;

use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::receipt::{ReceiptData, ReceiptModal, ReceiptView};
use crate::components::ui::{
    Badge, EmptyState, FieldError, Icon, Modal, MoneyText, PageHeader, SectionCard, Spinner,
};
use crate::data::returns::ReturnFilter;
use crate::domain::returns::{
    calculate_refund, ReturnDetail, ReturnDisposition, ReturnEligibility, ReturnRequest,
    ReturnSelection,
};
use crate::domain::sale::{PaymentMethod, Sale, SaleDetail, SaleStatus};
use crate::i18n::sale_status_key as status_key;
use crate::platform::clock::format_datetime;
use crate::services::{returns, services};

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
        PaymentMethod::Credit => crate::i18n::t(lang, "credit"),
    }
}

fn set_quantity(quantities: &mut HashMap<i64, i64>, id: i64, value: i64) {
    quantities.insert(id, value.max(0));
}

fn lookup_by_receipt(
    actor: &crate::domain::user::Actor,
    _state: &AppState,
    receipt_no: &str,
) -> Result<(SaleDetail, ReturnEligibility), crate::domain::errors::AppError> {
    let db = &services().db;
    let detail = returns::lookup_by_receipt(actor, db, receipt_no.trim())?;
    let eligibility = returns::eligibility(actor, db, detail.sale.id, false)?;
    Ok((detail, eligibility))
}

fn lookup_sale(
    actor: &crate::domain::user::Actor,
    _state: &AppState,
    sale_id: i64,
    receiptless: bool,
) -> Result<(SaleDetail, ReturnEligibility), crate::domain::errors::AppError> {
    let db = &services().db;
    let detail = returns::find_sale(actor, db, sale_id)?;
    let eligibility = returns::eligibility(actor, db, sale_id, receiptless)?;
    Ok((detail, eligibility))
}

#[component]
pub fn ReturnsPage() -> Element {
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
            ReturnWorkspace { on_done: move |_| tick += 1 }
            ReturnsList { refresh: tick }
        }
    }
}

#[component]
fn ReturnWorkspace(on_done: EventHandler<()>) -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();

    let mut receipt_no = use_signal(String::new);
    let mut receiptless = use_signal(|| false);
    let mut sale = use_signal(|| Option::<SaleDetail>::None);
    let mut eligibility = use_signal(|| Option::<ReturnEligibility>::None);
    let mut quantities = use_signal(HashMap::<i64, i64>::new);
    let mut dispositions = use_signal(HashMap::<i64, ReturnDisposition>::new);
    let mut reason = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);
    let mut busy = use_signal(|| false);
    let mut receipt = use_signal(|| Option::<ReturnDetail>::None);
    let mut search = use_signal(String::new);
    let mut search_results = use_signal(Vec::<Sale>::new);
    let mut searching = use_signal(|| false);
    let mut show_search = use_signal(|| false);
    let mut refund_method = use_signal(|| PaymentMethod::Cash);

    let current_eligibility = eligibility.read().clone();
    let current_sale = sale.read().clone();
    let current_outstanding = current_sale
        .as_ref()
        .and_then(|detail| detail.debt.as_ref())
        .map(|debt| debt.outstanding_minor)
        .unwrap_or(0);
    let is_credit_sale = current_sale
        .as_ref()
        .is_some_and(|detail| detail.sale.payment_method == PaymentMethod::Credit);
    let can_process = current_eligibility
        .as_ref()
        .map(|elig| elig.can_process)
        .unwrap_or(false);
    let denial_key = current_eligibility
        .as_ref()
        .and_then(|elig| elig.denial_key.clone());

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

    let mut clear_form = move || {
        sale.set(None);
        eligibility.set(None);
        quantities.set(HashMap::new());
        dispositions.set(HashMap::new());
        reason.set(String::new());
        note.set(String::new());
        receipt_no.set(String::new());
        search.set(String::new());
        search_results.set(Vec::new());
        show_search.set(false);
    };

    let mut load_receipt = move || {
        receiptless.set(false);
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
                dispositions.set(HashMap::new());
                sale.set(Some(detail));
                eligibility.set(Some(elig));
                reason.set(String::new());
                note.set(String::new());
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
        // AUD-07: blank query lists recent refundable sales (receiptless).
        searching.set(true);
        match returns::search_sales(&actor, &services().db, &value) {
            Ok(list) => {
                if list.is_empty() {
                    error.set(Some(tr("no_results").to_string()));
                } else {
                    error.set(None);
                }
                search_results.set(list);
            }
            Err(failure) => {
                search_results.set(Vec::new());
                error.set(Some(tr(&failure.key).to_string()));
            }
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
                dispositions.set(HashMap::new());
                sale.set(Some(detail));
                eligibility.set(Some(elig));
                reason.set(String::new());
                note.set(String::new());
                show_search.set(false);
                error.set(None);
            }
            Err(failure) => {
                sale.set(None);
                eligibility.set(None);
                quantities.set(HashMap::new());
                error.set(Some(tr(&failure.key).to_string()));
            }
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
                    Some(ReturnSelection {
                        sale_item_id: line.sale_item_id,
                        quantity: qty.min(line.remaining_quantity),
                        disposition: dispositions
                            .read()
                            .get(&line.sale_item_id)
                            .copied()
                            .unwrap_or(ReturnDisposition::Sellable),
                    })
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        if selected.is_empty() {
            error.set(Some(tr("select_items").to_string()));
            return;
        }
        let request = ReturnRequest {
            sale_id: elig.sale_id,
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
            monetary_refund_method: if is_credit_sale {
                Some(*refund_method.read())
            } else {
                None
            },
        };
        busy.set(true);
        error.set(None);
        let result = returns::create_return(&actor, &services().db, &request);
        busy.set(false);
        match result {
            Ok(detail) => {
                state.ok("return_saved");
                receipt.set(Some(detail));
                sale.set(None);
                eligibility.set(None);
                quantities.set(HashMap::new());
                dispositions.set(HashMap::new());
                reason.set(String::new());
                note.set(String::new());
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
                FieldError { message: error.read().clone() }
            }
        }

        if *show_search.read() {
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
                        icon: Some("search".to_string()),
                    }
                } else {
                    div { class: "table-wrap",
                        table { class: "data-table",
                            thead {
                                tr {
                                    th { "{tr(\"receipt_no\")}" }
                                    th { "{tr(\"date_time\")}" }
                                    th { "{tr(\"user\")}" }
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
                    div {
                        span { "{tr(\"date_time\")}" }
                        strong { dir: "ltr", "{format_datetime(detail.sale.created_at)}" }
                    }
                    div {
                        span { "{tr(\"user\")}" }
                        strong { "{detail.sale.cashier_name}" }
                    }
                    div {
                        span { "{tr(\"payment_method\")}" }
                        strong { "{payment_label(lang, detail.sale.payment_method)}" }
                    }
                    div {
                        span { "{tr(\"total\")}" }
                        strong { dir: "ltr",
                            "{crate::domain::money::format_minor(detail.sale.total_minor)}"
                        }
                    }
                    if let Some(deadline) = detail.sale.return_deadline_at {
                        div {
                            span { "{tr(\"return_window\")}" }
                            strong { dir: "ltr", "{format_datetime(deadline)}" }
                        }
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
                                                }
                                                td { dir: "ltr", "{line.sold_quantity}" }
                                                td { dir: "ltr", "{remaining}" }
                                                td { dir: "ltr", "{crate::domain::money::format_minor(refund)}" }
                                                td {
                                                    if !line.product_available {
                                                        Badge {
                                                            label: tr("deleted_product"),
                                                            tone: Some("danger".to_string()),
                                                        }
                                                    } else {
                                                        div { class: "qty-stepper",
                                                            button {
                                                                class: "qty-btn",
                                                                r#type: "button",
                                                                onclick: move |_| {
                                                                    quantities
                                                                        .with_mut(|map| {
                                                                            let current = map.get(&line_id).copied().unwrap_or(0);
                                                                            set_quantity(map, line_id, current - 1);
                                                                        });
                                                                },
                                                                Icon { name: "minus", size: 14 }
                                                            }
                                                            input {
                                                                r#type: "number",
                                                                min: "0",
                                                                max: "{remaining}",
                                                                class: "qty-input",
                                                                dir: "ltr",
                                                                value: "{qty}",
                                                                oninput: move |event| {
                                                                    let value = crate::domain::text::parse_user_int(&event.value()).unwrap_or(0);
                                                                    let value = value.clamp(0, remaining);
                                                                    quantities.with_mut(|map| set_quantity(map, line_id, value));
                                                                },
                                                            }
                                                            button {
                                                                class: "qty-btn",
                                                                r#type: "button",
                                                                onclick: move |_| {
                                                                    quantities
                                                                        .with_mut(|map| {
                                                                            let current = map.get(&line_id).copied().unwrap_or(0);
                                                                            set_quantity(map, line_id, current.saturating_add(1).min(remaining));
                                                                        });
                                                                },
                                                                Icon { name: "plus", size: 14 }
                                                            }
                                                        }
                                                        select {
                                                            class: "input",
                                                            value: dispositions
                                                                .read()
                                                                .get(&line_id)
                                                                .copied()
                                                                .unwrap_or(ReturnDisposition::Sellable)
                                                                .as_str(),
                                                            onchange: move |event| {
                                                                if let Some(value) = ReturnDisposition::parse(&event.value()) {
                                                                    dispositions
                                                                        .with_mut(|map| {
                                                                            map.insert(line_id, value);
                                                                        });
                                                                }
                                                            },
                                                            option { value: "sellable", "{tr(\"return_sellable\")}" }
                                                            option { value: "damaged", "{tr(\"return_damaged\")}" }
                                                            option { value: "write_off", "{tr(\"return_write_off\")}" }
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

                if is_credit_sale {
                    div { class: "callout warning",
                        div { class: "summary-row",
                            span { "{tr(\"current_outstanding\")}" }
                            strong { dir: "ltr",
                                "{crate::domain::money::format_minor(current_outstanding)}"
                            }
                        }
                        div { class: "summary-row",
                            span { "{tr(\"debt_reduction\")}" }
                            strong { dir: "ltr",
                                "{crate::domain::money::format_minor(selected_total.min(current_outstanding))}"
                            }
                        }
                        div { class: "summary-row",
                            span { "{tr(\"monetary_refund\")}" }
                            strong { dir: "ltr",
                                "{crate::domain::money::format_minor(selected_total.saturating_sub(current_outstanding))}"
                            }
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"refund_method\")}" }
                        select {
                            value: refund_method.read().as_str(),
                            onchange: move |event| {
                                refund_method
                                    .set(PaymentMethod::parse(&event.value()).unwrap_or(PaymentMethod::Cash))
                            },
                            option { value: "cash", "{tr(\"cash\")}" }
                            option { value: "card", "{tr(\"card\")}" }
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
                            disabled: *busy.read() || selected_total <= 0 || !can_process,
                            onclick: move |_| submit(),
                            if *busy.read() {
                                "{tr(\"loading\")}"
                            } else {
                                "{tr(\"process_return\")}"
                            }
                        }
                    }
                }
                if let Some(key) = &denial_key {
                    div { class: "callout danger", "{tr(key)}" }
                }
                // Card-refund note only applies to card sales (AUD-08).
                if current_sale.as_ref().is_some_and(|d| d.sale.payment_method == PaymentMethod::Card) {
                    p { class: "muted small", "{tr(\"card_refund_note\")}" }
                }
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
fn ReturnsList(refresh: Signal<u32>) -> Element {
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
                                title: tr("no_returns").to_string(),
                                hint: Some(tr("no_data").to_string()),
                                icon: Some("rotate-ccw".to_string()),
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
                                            th { "{tr(\"user\")}" }
                                            th { "{tr(\"reason\")}" }
                                            th { "{tr(\"refund_total\")}" }
                                            th { "{tr(\"payment_method\")}" }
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
                                                                tone: Some(
                                                                    match item.payment_method {
                                                                        PaymentMethod::Cash => "success",
                                                                        PaymentMethod::Card => "info",
                                                                        PaymentMethod::Credit => "warning",
                                                                    }
                                                                        .to_string(),
                                                                ),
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
                            crate::platform::print::print();
                        },
                        "{tr(\"print_receipt\")}"
                    }
                },
                div { class: "receipt-detail-meta",
                    div {
                        span { "{tr(\"return_details\")}" }
                        strong { dir: "ltr", "{detail.ret.return_no}" }
                    }
                    div {
                        span { "{tr(\"original_receipt\")}" }
                        strong { dir: "ltr", "{detail.ret.sale_receipt_no}" }
                    }
                    div {
                        span { "{tr(\"user\")}" }
                        strong { "{detail.ret.processed_by_name}" }
                    }
                    div {
                        span { "{tr(\"refund_total\")}" }
                        strong { dir: "ltr",
                            "{crate::domain::money::format_minor(detail.ret.total_minor)} {symbol}"
                        }
                    }
                }
                ReceiptView { data: ReceiptData::Refund(detail), print_area: true }
            }
        }
    }
}
