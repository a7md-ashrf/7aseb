use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::receipt::PurchaseReceiptModal;
use crate::components::ui::{
    Badge, ConfirmDialog, EmptyState, FieldError, Modal, PageHeader, SectionCard, Spinner, StatCard,
};
use crate::data::products::ProductFilter;
use crate::data::stock::{MovementType, StockMovement};
use crate::domain::product::Product;
use crate::i18n::movement_key;
use crate::platform::clock::format_datetime;
use crate::services::{catalog, inventory, reports, services};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AdjustMode {
    Delta,
    Set,
    Damage,
}

#[component]
pub fn InventoryPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let is_admin = state.is_admin();

    let mut query_input = use_signal(String::new);
    let mut applied_query = use_signal(String::new);
    let mut low_only = use_signal(|| false);
    let mut tick = use_signal(|| 0u32);
    let mut adjust_target = use_signal(|| Option::<Product>::None);
    let mut adjust_mode = use_signal(|| AdjustMode::Delta);
    let mut adjust_value = use_signal(String::new);
    let mut adjust_reason = use_signal(String::new);
    let mut adjust_error = use_signal(|| Option::<String>::None);
    let mut purchase_receipt =
        use_signal(|| Option::<crate::domain::treasury::PurchaseReceipt>::None);
    let mut unit_cost = use_signal(String::new);
    let mut pay_cash = use_signal(String::new);
    let mut pay_card = use_signal(String::new);
    let mut pay_bank = use_signal(String::new);
    let mut pay_wallet = use_signal(String::new);
    let mut external_amount = use_signal(String::new);
    let mut external_method = use_signal(|| crate::domain::treasury::TreasuryMethod::Cash);
    let mut show_repair = use_signal(|| false);
    let mut error = use_signal(|| Option::<String>::None);
    let mut movement_target = use_signal(|| Option::<Product>::None);

    let report = use_resource(move || {
        let _ = tick();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || match actor {
                Some(actor) => reports::inventory_report(&actor, &db),
                None => Ok(reports::InventoryReport {
                    total_products: 0,
                    total_units: 0,
                    cost_value_minor: 0,
                    retail_value_minor: 0,
                }),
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

    let mismatches = use_resource(move || {
        let _ = tick();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || match actor {
                Some(actor) => inventory::reconciliation(&actor, &db),
                None => Ok(Vec::new()),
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

    let mut products = use_resource(move || {
        let _ = tick();
        let query = applied_query.read().clone();
        let low = *low_only.read();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                catalog::list_products(
                    &actor,
                    &db,
                    &ProductFilter {
                        query,
                        category_id: None,
                        only_active: false,
                        low_stock: low,
                        limit: 200,
                        offset: 0,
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

    let mut movements = use_resource(move || {
        let _ = tick();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || match actor {
                Some(actor) => reports::movements(&actor, &db, 60),
                None => Ok(Vec::new()),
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

    let history = use_resource(move || {
        let target = movement_target.read().clone();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || match (actor, target) {
                (Some(actor), Some(product)) => {
                    inventory::history_for_product(&actor, &db, product.id, 100)
                }
                _ => Ok(Vec::new()),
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

    let mut open_adjust = move |product: Product| {
        let product_cost = product.cost_minor;
        adjust_target.set(Some(product));
        adjust_mode.set(AdjustMode::Set);
        adjust_value.set(String::new());
        adjust_reason.set(String::new());
        adjust_error.set(None);
        unit_cost.set(crate::domain::money::format_minor(product_cost));
        pay_cash.set(String::new());
        pay_card.set(String::new());
        pay_bank.set(String::new());
        pay_wallet.set(String::new());
        external_amount.set(String::new());
    };

    let mut apply_adjust = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(product) = adjust_target.read().clone() else {
            return;
        };
        let reason = adjust_reason.read().trim().to_string();
        if reason.is_empty() {
            adjust_error.set(Some(tr("adjustment_reason_required").to_string()));
            return;
        }
        let raw = adjust_value.read().trim().to_string();
        let parsed = raw.parse::<i64>();
        let result: crate::domain::errors::AppResult<()> = match *adjust_mode.read() {
            AdjustMode::Delta => match parsed {
                Ok(delta) if delta > 0 => (|| {
                    let unit = crate::domain::money::parse_amount(&unit_cost.read())
                        .map(|value| value.minor())
                        .ok_or_else(|| {
                            crate::domain::errors::AppError::new("error.invalid_amount")
                        })?;
                    if unit <= 0 {
                        return Err(crate::domain::errors::AppError::new("error.price_positive"));
                    }
                    let mut payments = Vec::new();
                    for (method, value) in [
                        (
                            crate::domain::treasury::TreasuryMethod::Cash,
                            pay_cash.read().clone(),
                        ),
                        (
                            crate::domain::treasury::TreasuryMethod::Card,
                            pay_card.read().clone(),
                        ),
                        (
                            crate::domain::treasury::TreasuryMethod::Bank,
                            pay_bank.read().clone(),
                        ),
                        (
                            crate::domain::treasury::TreasuryMethod::Wallet,
                            pay_wallet.read().clone(),
                        ),
                    ] {
                        if value.trim().is_empty() {
                            continue;
                        }
                        let amount = crate::domain::money::parse_amount(&value)
                            .map(|value| value.minor())
                            .ok_or_else(|| {
                                crate::domain::errors::AppError::new("error.invalid_amount")
                            })?;
                        if amount > 0 {
                            payments.push(crate::domain::treasury::PurchasePayment {
                                source_kind:
                                    crate::domain::treasury::PurchaseSourceKind::PosComponent,
                                method,
                                amount_minor: amount,
                            });
                        }
                    }
                    let external = external_amount.read().clone();
                    if !external.trim().is_empty() {
                        let amount = crate::domain::money::parse_amount(&external)
                            .map(|value| value.minor())
                            .ok_or_else(|| {
                                crate::domain::errors::AppError::new("error.invalid_amount")
                            })?;
                        if amount > 0 {
                            payments.push(crate::domain::treasury::PurchasePayment {
                                source_kind: crate::domain::treasury::PurchaseSourceKind::External,
                                method: *external_method.read(),
                                amount_minor: amount,
                            });
                        }
                    }
                    crate::services::purchases::restock(
                        &actor,
                        &services().db,
                        &[crate::domain::treasury::PurchaseLineInput {
                            product_id: product.id,
                            quantity: delta,
                            unit_cost_minor: unit,
                        }],
                        &payments,
                        None,
                        Some(&reason),
                    )
                    .map(|id| {
                        if let Ok(receipt) =
                            crate::services::purchases::detail(&actor, &services().db, id)
                        {
                            purchase_receipt.set(Some(receipt));
                        }
                    })
                })(),
                Ok(delta) if delta < 0 => inventory::adjust(
                    &actor,
                    &services().db,
                    product.id,
                    delta,
                    &reason,
                    MovementType::Adjustment,
                )
                .map(|_| ()),
                Ok(_) => Err(crate::domain::errors::AppError::new(
                    "error.stock_no_change",
                )),
                Err(_) => Err(crate::domain::errors::AppError::new("error.invalid_amount")),
            },
            AdjustMode::Set => match parsed {
                Ok(value) if value >= 0 => {
                    inventory::set_stock(&actor, &services().db, product.id, value, &reason, true)
                        .map(|_| ())
                }
                Ok(_) => Err(crate::domain::errors::AppError::new("error.negative_value")),
                Err(_) => Err(crate::domain::errors::AppError::new("error.invalid_amount")),
            },
            AdjustMode::Damage => match parsed {
                Ok(qty) if qty > 0 => {
                    inventory::damage(&actor, &services().db, product.id, qty, &reason).map(|_| ())
                }
                Ok(_) => Err(crate::domain::errors::AppError::new(
                    "error.quantity_positive",
                )),
                Err(_) => Err(crate::domain::errors::AppError::new("error.invalid_amount")),
            },
        };
        match result {
            Ok(()) => {
                state.ok("stock_adjusted");
                adjust_target.set(None);
                tick += 1;
                products.restart();
                movements.restart();
                error.set(None);
            }
            Err(failure) => adjust_error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let mut repair = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        match inventory::repair_reconciliation(&actor, &services().db) {
            Ok(count) => {
                show_repair.set(false);
                state.ok("ledger_repaired");
                tracing::info!(count, "repaired ledger rows");
                tick += 1;
                products.restart();
                movements.restart();
            }
            Err(failure) => {
                show_repair.set(false);
                error.set(Some(tr(&failure.key).to_string()));
            }
        }
    };

    let adjust_value_now = adjust_target.read().clone();
    let adjust_is_purchase = *adjust_mode.read() == AdjustMode::Delta
        && adjust_value
            .read()
            .trim()
            .parse::<i64>()
            .map(|value| value > 0)
            .unwrap_or(false);
    let movement_value = movement_target.read().clone();
    let symbol_for_cards = symbol.clone();
    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("nav.inventory").to_string(),
                subtitle: Some(tr("stock_ledger").to_string()),
                actions: rsx! {
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        onclick: move |_| {
                            tick += 1;
                            products.restart();
                            movements.restart();
                        },
                        "{tr(\"refresh\")}"
                    }
                },
            }

            match report() {
                None => rsx! {
                    Spinner { label: Some(tr("loading").to_string()) }
                },
                Some(Err(failure)) => rsx! {
                    EmptyState {
                        title: tr(&failure.key).to_string(),
                        icon: Some("alert-circle".to_string()),
                    }
                },
                Some(Ok(data)) => rsx! {
                    div { class: "stat-grid",
                        StatCard {
                            label: tr("inventory_value_cost").to_string(),
                            value: format!(
                                "{} {}",
                                crate::domain::money::format_minor(data.cost_value_minor),
                                symbol_for_cards,
                            ),
                            icon: Some("coins".to_string()),
                        }
                        StatCard {
                            label: tr("inventory_value_retail").to_string(),
                            value: format!(
                                "{} {}",
                                crate::domain::money::format_minor(data.retail_value_minor),
                                symbol_for_cards,
                            ),
                            tone: Some("tone-green".to_string()),
                            icon: Some("trending-up".to_string()),
                        }
                        StatCard {
                            label: tr("total_units").to_string(),
                            value: data.total_units.to_string(),
                            icon: Some("boxes".to_string()),
                        }
                        StatCard {
                            label: tr("products_count").to_string(),
                            value: data.total_products.to_string(),
                            icon: Some("package".to_string()),
                        }
                    }
                },
            }

            match mismatches() {
                Some(Ok(list)) if !list.is_empty() => rsx! {
                    div { class: "callout danger",
                        strong { "{tr(\"ledger_mismatch\")}" }
                        p { class: "muted small", "{list.len()} {tr(\"mismatch\")}" }
                        div { class: "table-wrap",
                            table { class: "data-table compact",
                                thead {
                                    tr {
                                        th { "{tr(\"product_name\")}" }
                                        th { "{tr(\"stock\")}" }
                                        th { "{tr(\"reference\")}" }
                                    }
                                }
                                tbody {
                                    for item in list.iter() {
                                        tr { key: "{item.product_id}",
                                            td { "{item.product_name}" }
                                            td { dir: "ltr", "{item.cached_stock}" }
                                            td { dir: "ltr", "{item.ledger_sum}" }
                                        }
                                    }
                                }
                            }
                        }
                        if is_admin {
                            button {
                                class: "btn btn-danger",
                                r#type: "button",
                                onclick: move |_| show_repair.set(true),
                                "{tr(\"repair_ledger\")}"
                            }
                        }
                    }
                },
                Some(Err(failure)) => rsx! {
                    div { class: "callout danger", "{tr(&failure.key)}" }
                },
                _ => rsx! {},
            }

            FieldError { message: error.read().clone() }

            SectionCard {
                title: tr("stock_ledger").to_string(),
                subtitle: Some(tr("stock_qty").to_string()),
                actions: rsx! {
                    div { class: "row gap-xs",
                        label { class: "check-row",
                            input {
                                r#type: "checkbox",
                                checked: *low_only.read(),
                                onchange: move |event| low_only.set(event.checked()),
                            }
                            span { "{tr(\"low_stock_only\")}" }
                        }
                    }
                },
                div { class: "row gap-sm filter-row",
                    input {
                        r#type: "text",
                        class: "grow",
                        placeholder: "{tr(\"search_products\")}",
                        value: "{query_input}",
                        oninput: move |event| query_input.set(event.value()),
                        onkeydown: move |event: KeyboardEvent| {
                            if event.key() == Key::Enter {
                                event.prevent_default();
                                applied_query.set(query_input.read().trim().to_string());
                            }
                        },
                    }
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        onclick: move |_| applied_query.set(query_input.read().trim().to_string()),
                        "{tr(\"search\")}"
                    }
                }
                match products() {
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
                                    title: tr("no_products_found").to_string(),
                                    icon: Some("package".to_string()),
                                }
                            }
                        } else {
                            rsx! {
                                div { class: "table-wrap",
                                    table { class: "data-table",
                                        thead {
                                            tr {
                                                th { "{tr(\"product_name\")}" }
                                                th { "{tr(\"sku\")}" }
                                                th { "{tr(\"stock\")}" }
                                                th { "{tr(\"reorder_level\")}" }
                                                th { "{tr(\"cost\")}" }
                                                th { "{tr(\"actions\")}" }
                                            }
                                        }
                                        tbody {
                                            for product in items.iter().cloned() {
                                                {
                                                    let adjust_product = product.clone();
                                                    let history_product = product.clone();
                                                    let stock_class = if product.stock_qty <= 0 {
                                                        "stock-pill out"
                                                    } else if product.is_low_stock() {
                                                        "stock-pill low"
                                                    } else {
                                                        "stock-pill"
                                                    };
                                                    rsx! {
                                                        tr { key: "{product.id}",
                                                            td {
                                                                strong { "{product.name}" }
                                                                if !product.is_active {
                                                                    Badge {
                                                                        label: tr("inactive").to_string(),
                                                                        tone: Some("neutral".to_string()),
                                                                    }
                                                                }
                                                            }
                                                            td { dir: "ltr", "{product.sku}" }
                                                            td {
                                                                span { class: stock_class, dir: "ltr", "{product.stock_qty}" }
                                                            }
                                                            td { dir: "ltr", "{product.reorder_level}" }
                                                            td { dir: "ltr", "{crate::domain::money::format_minor(product.cost_minor)}" }
                                                            td {
                                                                div { class: "row gap-xs",
                                                                    if is_admin {
                                                                        button {
                                                                            class: "btn btn-secondary btn-sm",
                                                                            r#type: "button",
                                                                            onclick: move |_| open_adjust(adjust_product.clone()),
                                                                            "{tr(\"adjust_stock\")}"
                                                                        }
                                                                    }
                                                                    button {
                                                                        class: "btn btn-ghost btn-sm",
                                                                        r#type: "button",
                                                                        onclick: move |_| movement_target.set(Some(history_product.clone())),
                                                                        "{tr(\"movement_history\")}"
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

            SectionCard {
                title: tr("movement_history").to_string(),
                subtitle: Some(tr("movement_type").to_string()),
                match movements() {
                    None => rsx! {
                        Spinner {}
                    },
                    Some(Err(failure)) => rsx! {
                        EmptyState { title: tr(&failure.key).to_string() }
                    },
                    Some(Ok(items)) => {
                        if items.is_empty() {
                            rsx! {
                                EmptyState { title: tr("no_data").to_string() }
                            }
                        } else {
                            rsx! {
                                div { class: "table-wrap",
                                    table { class: "data-table compact",
                                        thead {
                                            tr {
                                                th { "{tr(\"date_time\")}" }
                                                th { "{tr(\"product_name\")}" }
                                                th { "{tr(\"delta\")}" }
                                                th { "{tr(\"balance_after\")}" }
                                                th { "{tr(\"movement_type\")}" }
                                                th { "{tr(\"actor\")}" }
                                                th { "{tr(\"reason\")}" }
                                            }
                                        }
                                        tbody {
                                            for movement in items.iter().cloned() {
                                                MovementRow { key: "{movement.id}", movement, lang }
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

        if let Some(product) = adjust_value_now {
            Modal {
                title: format!("{} — {}", tr("adjust_stock"), product.name),
                on_close: move |_| adjust_target.set(None),
                footer: rsx! {
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        onclick: move |_| adjust_target.set(None),
                        "{tr(\"cancel\")}"
                    }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| apply_adjust(),
                        "{tr(\"save\")}"
                    }
                },
                div { class: "segmented",
                    button {
                        class: if *adjust_mode.read() == AdjustMode::Set { "active" } else { "" },
                        r#type: "button",
                        onclick: move |_| adjust_mode.set(AdjustMode::Set),
                        "{tr(\"set_stock\")}"
                    }
                    button {
                        class: if *adjust_mode.read() == AdjustMode::Delta { "active" } else { "" },
                        r#type: "button",
                        onclick: move |_| adjust_mode.set(AdjustMode::Delta),
                        "{tr(\"adjust_stock\")}"
                    }
                    button {
                        class: if *adjust_mode.read() == AdjustMode::Damage { "active" } else { "" },
                        r#type: "button",
                        onclick: move |_| adjust_mode.set(AdjustMode::Damage),
                        "{tr(\"damage\")}"
                    }
                }
                div { class: "summary-row",
                    span { "{tr(\"stock\")}" }
                    strong { dir: "ltr", "{product.stock_qty}" }
                }
                label { class: "field",
                    span {
                        if *adjust_mode.read() == AdjustMode::Set {
                            "{tr(\"counted_qty\")}"
                        } else if *adjust_mode.read() == AdjustMode::Damage {
                            "{tr(\"quantity\")}"
                        } else {
                            "{tr(\"delta\")}"
                        }
                    }
                    input {
                        r#type: "number",
                        dir: "ltr",
                        class: "amount-input",
                        value: "{adjust_value}",
                        oninput: move |event| adjust_value.set(event.value()),
                    }
                    if *adjust_mode.read() == AdjustMode::Delta {
                        span { class: "hint", "-5 / 5" }
                    }
                }
                label { class: "field",
                    span { "{tr(\"reason\")} *" }
                    textarea {
                        rows: 2,
                        value: "{adjust_reason}",
                        oninput: move |event| adjust_reason.set(event.value()),
                    }
                }
                if adjust_is_purchase {
                    label { class: "field",
                        span { "{tr(\"unit_cost\")}" }
                        input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{unit_cost}", oninput: move |event| unit_cost.set(event.value()) }
                    }
                    div { class: "form-grid",
                        label { class: "field", span { "{tr(\"cash\")}" } input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{pay_cash}", oninput: move |event| pay_cash.set(event.value()) } }
                        label { class: "field", span { "{tr(\"card\")}" } input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{pay_card}", oninput: move |event| pay_card.set(event.value()) } }
                        label { class: "field", span { "{tr(\"bank\")}" } input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{pay_bank}", oninput: move |event| pay_bank.set(event.value()) } }
                        label { class: "field", span { "{tr(\"wallet\")}" } input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{pay_wallet}", oninput: move |event| pay_wallet.set(event.value()) } }
                    }
                    div { class: "form-grid",
                        label { class: "field",
                            span { "{tr(\"external_payment\")}" }
                            input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{external_amount}", oninput: move |event| external_amount.set(event.value()) }
                        }
                        label { class: "field",
                            span { "{tr(\"payment_method\")}" }
                            select {
                                value: external_method.read().as_str(),
                                onchange: move |event| external_method.set(crate::domain::treasury::TreasuryMethod::parse(&event.value()).unwrap_or(crate::domain::treasury::TreasuryMethod::Cash)),
                                for method in crate::domain::treasury::TreasuryMethod::ALL {
                                    option { key: "{method.as_str()}", value: "{method.as_str()}", "{tr(method.label_key())}" }
                                }
                            }
                        }
                    }
                }
                FieldError { message: adjust_error.read().clone() }
            }
        }

        if let Some(product) = movement_value {
            Modal {
                title: format!("{} — {}", tr("movement_history"), product.name),
                wide: true,
                on_close: move |_| movement_target.set(None),
                match history() {
                    None => rsx! {
                        Spinner {}
                    },
                    Some(Err(failure)) => rsx! {
                        EmptyState { title: tr(&failure.key).to_string() }
                    },
                    Some(Ok(items)) => {
                        if items.is_empty() {
                            rsx! {
                                EmptyState { title: tr("no_data").to_string() }
                            }
                        } else {
                            rsx! {
                                div { class: "table-wrap",
                                    table { class: "data-table compact",
                                        thead {
                                            tr {
                                                th { "{tr(\"date_time\")}" }
                                                th { "{tr(\"product\")}" }
                                                th { "{tr(\"delta\")}" }
                                                th { "{tr(\"balance_after\")}" }
                                                th { "{tr(\"movement_type\")}" }
                                                th { "{tr(\"user\")}" }
                                                th { "{tr(\"reason\")}" }
                                            }
                                        }
                                        tbody {
                                            for movement in items.iter().cloned() {
                                                MovementRow { key: "{movement.id}", movement, lang }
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

        if *show_repair.read() {
            ConfirmDialog {
                title: tr("repair_ledger").to_string(),
                message: tr("are_you_sure").to_string(),
                confirm_label: tr("repair_ledger").to_string(),
                danger: true,
                on_confirm: move |_| repair(),
                on_cancel: move |_| show_repair.set(false),
            }
        }
        if let Some(data) = purchase_receipt.read().clone() {
            PurchaseReceiptModal {
                data,
                on_close: move |_| purchase_receipt.set(None),
            }
        }
    }
}

#[component]
fn MovementRow(movement: StockMovement, lang: crate::i18n::Language) -> Element {
    let tr = move |key: &str| crate::i18n::t(lang, key);
    rsx! {
        tr {
            td { dir: "ltr", "{format_datetime(movement.created_at)}" }
            td {
                if movement.product_name.is_empty() {
                    span { "—" }
                } else {
                    span { "{movement.product_name}" }
                    div { class: "muted small", dir: "ltr", "{movement.sku}" }
                }
            }
            td {
                span {
                    class: if movement.delta >= 0 { "delta-positive" } else { "delta-negative" },
                    dir: "ltr",
                    "{movement.delta}"
                }
            }
            td { dir: "ltr", "{movement.balance_after}" }
            td { "{tr(movement_key(movement.movement_type))}" }
            td { "{movement.actor_name}" }
            td {
                if let Some(reason) = &movement.reason {
                    span { class: "truncate", "{reason}" }
                } else {
                    span { class: "muted", "—" }
                }
            }
        }
    }
}
