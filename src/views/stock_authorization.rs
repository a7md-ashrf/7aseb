use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::receipt::PurchaseReceiptModal;
use crate::components::ui::{Badge, EmptyState, FieldError, PageHeader, SectionCard, Spinner};
use crate::data::products::ProductFilter;
use crate::data::stock_keys::StockAuthorizationKey;
use crate::domain::product::Product;
use crate::domain::user::User;
use crate::platform::clock::format_datetime;
use crate::services::{catalog, services, stock_authorization, users};

#[component]
pub fn StockAuthorizationPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let is_admin = state.is_admin();
    let mut refresh = use_signal(|| 0u32);

    let mut cashier_id = use_signal(|| Option::<i64>::None);
    let mut expiry_hours = use_signal(|| "24".to_string());
    let mut max_uses = use_signal(|| "1".to_string());
    let mut batch_count = use_signal(|| "1".to_string());
    let mut current_password = use_signal(String::new);
    let mut generation_error = use_signal(|| Option::<String>::None);
    let mut generated = use_signal(Vec::<(String, String)>::new);

    let mut key_code = use_signal(String::new);
    let mut stock_lines = use_signal(|| vec![(String::new(), "1".to_string(), "1".to_string())]);
    let mut reason = use_signal(String::new);
    let mut pay_cash = use_signal(String::new);
    let mut pay_card = use_signal(String::new);
    let mut pay_bank = use_signal(String::new);
    let mut pay_wallet = use_signal(String::new);
    let mut consume_error = use_signal(|| Option::<String>::None);
    let mut consume_ok = use_signal(|| Option::<String>::None);
    let mut purchase_receipt =
        use_signal(|| Option::<crate::domain::treasury::PurchaseReceipt>::None);

    let cashiers = use_resource(move || async move {
        let actor = state.actor();
        tokio::task::spawn_blocking(move || {
            let (Some(actor), true) = (actor, is_admin) else {
                return Ok(Vec::new());
            };
            users::list(&actor, &services().db)
        })
        .await
        .unwrap_or_else(|error| {
            Err(crate::domain::errors::err_detail(
                "error.database",
                error.to_string(),
            ))
        })
    });
    let products = use_resource(move || async move {
        let actor = state.actor();
        tokio::task::spawn_blocking(move || {
            let Some(actor) = actor else {
                return Ok(Vec::new());
            };
            catalog::list_products(
                &actor,
                &services().db,
                &ProductFilter {
                    query: String::new(),
                    category_id: None,
                    only_active: true,
                    low_stock: false,
                    limit: 0,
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
    });
    let keys = use_resource(move || {
        let _ = refresh();
        async move {
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                stock_authorization::list(&actor, &services().db, 200)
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

    let cashier_list: Vec<User> = match cashiers() {
        Some(Ok(items)) => items,
        _ => Vec::new(),
    };
    let product_list: Vec<Product> = match products() {
        Some(Ok(items)) => items,
        _ => Vec::new(),
    };
    let stock_line_values = stock_lines.read().clone();

    let mut generate = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(cashier) = *cashier_id.read() else {
            generation_error.set(Some(tr("required")));
            return;
        };
        let Ok(hours) = expiry_hours.read().trim().parse::<i64>() else {
            generation_error.set(Some(tr("error.invalid_amount")));
            return;
        };
        let Ok(count) = batch_count.read().trim().parse::<usize>() else {
            generation_error.set(Some(tr("error.invalid_amount")));
            return;
        };
        let Ok(uses) = max_uses.read().trim().parse::<i64>() else {
            generation_error.set(Some(tr("error.invalid_amount")));
            return;
        };
        let expires_at =
            crate::platform::clock::now_ms().saturating_add(hours.saturating_mul(60 * 60 * 1000));
        let password = current_password.read().clone();
        match stock_authorization::generate(
            &actor,
            &services().db,
            services().hasher.as_ref(),
            &password,
            cashier,
            expires_at,
            uses,
            count,
        ) {
            Ok(items) => {
                generated.set(
                    items
                        .into_iter()
                        .map(|item| (item.id.to_string(), item.code))
                        .collect(),
                );
                current_password.set(String::new());
                generation_error.set(None);
                refresh += 1;
            }
            Err(failure) => generation_error.set(Some(tr(&failure.key))),
        }
    };

    let mut consume = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let mut parsed = Vec::new();
        for (product, quantity, unit_cost) in stock_lines.read().iter() {
            let Some(product_id) = product.parse::<i64>().ok() else {
                consume_error.set(Some(tr("select_product")));
                return;
            };
            let Ok(quantity) = quantity.trim().parse::<i64>() else {
                consume_error.set(Some(tr("error.invalid_amount")));
                return;
            };
            let Some(unit_cost) =
                crate::domain::money::parse_amount(unit_cost).map(|value| value.minor())
            else {
                consume_error.set(Some(tr("error.invalid_amount")));
                return;
            };
            if quantity <= 0 || unit_cost <= 0 {
                consume_error.set(Some(tr("error.quantity_positive")));
                return;
            }
            parsed.push(crate::domain::treasury::PurchaseLineInput {
                product_id,
                quantity,
                unit_cost_minor: unit_cost,
            });
        }
        if parsed.is_empty() {
            consume_error.set(Some(tr("select_product")));
            return;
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
            let Some(amount) =
                crate::domain::money::parse_amount(&value).map(|value| value.minor())
            else {
                consume_error.set(Some(tr("error.invalid_amount")));
                return;
            };
            if amount <= 0 {
                continue;
            }
            payments.push(crate::domain::treasury::PurchasePayment {
                source_kind: crate::domain::treasury::PurchaseSourceKind::PosComponent,
                method,
                amount_minor: amount,
            });
        }
        if payments.is_empty() {
            consume_error.set(Some(tr("purchase_payment_required")));
            return;
        }
        let code = key_code.read().clone();
        let reason_text = reason.read().clone();
        match stock_authorization::consume(
            &actor,
            &services().db,
            services().hasher.as_ref(),
            &code,
            &reason_text,
            &parsed,
            &payments,
        ) {
            Ok(result) => {
                consume_ok.set(Some(format!(
                    "{} {} / {} {}",
                    result.lines.len(),
                    tr("products_count"),
                    result.total_quantity,
                    tr("quantity")
                )));
                if let Ok(receipt) =
                    crate::services::purchases::detail(&actor, &services().db, result.purchase_id)
                {
                    purchase_receipt.set(Some(receipt));
                }
                key_code.set(String::new());
                stock_lines.set(vec![(String::new(), "1".to_string(), "1".to_string())]);
                reason.set(String::new());
                pay_cash.set(String::new());
                pay_card.set(String::new());
                pay_bank.set(String::new());
                pay_wallet.set(String::new());
                consume_error.set(None);
                refresh += 1;
            }
            Err(failure) => consume_error.set(Some(tr(&failure.key))),
        }
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("stock_authorizations"),
                subtitle: Some(if is_admin { tr("stock_key_generate") } else { tr("stock_key_consume") }),
            }

            if !is_admin {
                SectionCard { title: tr("stock_key_consume").to_string(),
                    div { class: "form-grid",
                        label { class: "field span-2",
                            span { "{tr(\"stock_key\")}" }
                            input {
                                r#type: "text",
                                dir: "ltr",
                                value: "{key_code}",
                                oninput: move |event| key_code.set(event.value()),
                            }
                        }
                        div { class: "span-2 stack",
                            for (index, (product, qty, unit_cost)) in stock_line_values.iter().cloned().enumerate() {
                                div { class: "row gap-sm", key: "{index}",
                                    select {
                                        class: "grow",
                                        value: product,
                                        onchange: move |event| {
                                            let value = event.value();
                                            stock_lines.with_mut(|lines| lines[index].0 = value);
                                        },
                                        option { value: "", "{tr(\"select_product\")}" }
                                        for item in product_list.iter() {
                                            option {
                                                key: "{item.id}",
                                                value: "{item.id}",
                                                "{item.name} ({item.sku})"
                                            }
                                        }
                                    }
                                    input {
                                        r#type: "number",
                                        min: "1",
                                        dir: "ltr",
                                        style: "max-width: 100px",
                                        value: "{qty}",
                                        oninput: move |event| {
                                            let value = event.value();
                                            stock_lines.with_mut(|lines| lines[index].1 = value);
                                        },
                                    }
                                    input {
                                        r#type: "text",
                                        inputmode: "numeric",
                                        dir: "ltr",
                                        style: "max-width: 110px",
                                        placeholder: "{tr(\"unit_cost\")}",
                                        value: "{unit_cost}",
                                        oninput: move |event| {
                                            let value = event.value();
                                            stock_lines.with_mut(|lines| lines[index].2 = value);
                                        },
                                    }
                                    if stock_line_values.len() > 1 {
                                        button {
                                            class: "btn btn-ghost btn-sm",
                                            r#type: "button",
                                            onclick: move |_| {
                                                stock_lines
                                                    .with_mut(|lines| {
                                                        lines.remove(index);
                                                    });
                                            },
                                            "×"
                                        }
                                    }
                                }
                            }
                            button {
                                class: "btn btn-secondary btn-sm",
                                r#type: "button",
                                onclick: move |_| stock_lines.with_mut(|lines| lines.push((String::new(), "1".to_string(), "1".to_string()))),
                                "{tr(\"add_line\")}"
                            }
                        }
                        div { class: "span-2 form-grid",
                            label { class: "field",
                                span { "{tr(\"cash\")}" }
                                input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{pay_cash}", oninput: move |event| pay_cash.set(event.value()) }
                            }
                            label { class: "field",
                                span { "{tr(\"card\")}" }
                                input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{pay_card}", oninput: move |event| pay_card.set(event.value()) }
                            }
                            label { class: "field",
                                span { "{tr(\"bank\")}" }
                                input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{pay_bank}", oninput: move |event| pay_bank.set(event.value()) }
                            }
                            label { class: "field",
                                span { "{tr(\"wallet\")}" }
                                input { r#type: "text", inputmode: "numeric", dir: "ltr", value: "{pay_wallet}", oninput: move |event| pay_wallet.set(event.value()) }
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"reason\")}" }
                            input {
                                r#type: "text",
                                value: "{reason}",
                                oninput: move |event| reason.set(event.value()),
                            }
                        }
                    }
                    if let Some(name) = consume_ok.read().clone() {
                        div { class: "callout success", "{name}" }
                    }
                    FieldError { message: consume_error.read().clone() }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| consume(),
                        "{tr(\"save\")}"
                    }
                }
            }

            if is_admin {
                SectionCard { title: tr("stock_key_generate").to_string(),
                    div { class: "form-grid",
                        label { class: "field",
                            span { "{tr(\"cashier\")}" }
                            select {
                                value: (*cashier_id.read()).map(|id| id.to_string()).unwrap_or_default(),
                                onchange: move |event| cashier_id.set(event.value().parse::<i64>().ok()),
                                option { value: "", "—" }
                                for user in cashier_list.iter().filter(|u| u.is_active && !u.role.is_admin()) {
                                    option { key: "{user.id}", value: "{user.id}", "{user.display_name}" }
                                }
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"expires_in_hours\")}" }
                            input {
                                r#type: "number",
                                min: "1",
                                dir: "ltr",
                                value: "{expiry_hours}",
                                oninput: move |event| expiry_hours.set(event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"uses_per_key\")}" }
                            input {
                                r#type: "number",
                                min: "1",
                                dir: "ltr",
                                value: "{max_uses}",
                                oninput: move |event| max_uses.set(event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"count\")}" }
                            input {
                                r#type: "number",
                                min: "1",
                                max: "50",
                                dir: "ltr",
                                value: "{batch_count}",
                                oninput: move |event| batch_count.set(event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"current_password\")}" }
                            input {
                                r#type: "password",
                                value: "{current_password}",
                                oninput: move |event| current_password.set(event.value()),
                            }
                        }
                    }
                    FieldError { message: generation_error.read().clone() }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| generate(),
                        "{tr(\"stock_key_generate\")}"
                    }
                    if !generated.read().is_empty() {
                        div { class: "callout warning",
                            p { "{tr(\"stock_key_show_once\")}" }
                            for (id, code) in generated.read().iter() {
                                div { key: "{id}", class: "mono", dir: "ltr", "{code}" }
                            }
                        }
                    }
                }

                SectionCard { title: tr("stock_authorizations").to_string(),
                    match keys() {
                        None => rsx! {
                            Spinner { label: Some(tr("loading").to_string()) }
                        },
                        Some(Err(error)) => rsx! {
                            EmptyState { title: tr(&error.key).to_string(), icon: Some("alert-circle".to_string()) }
                        },
                        Some(Ok(items)) if items.is_empty() => rsx! {
                            EmptyState { title: tr("no_data").to_string(), icon: Some("key-round".to_string()) }
                        },
                        Some(Ok(items)) => rsx! {
                            div { class: "table-wrap",
                                table { class: "data-table compact",
                                    thead {
                                        tr {
                                            th { "{tr(\"id\")}" }
                                            th { "{tr(\"cashier\")}" }
                                            th { "{tr(\"used\")}" }
                                            th { "{tr(\"status\")}" }
                                            th { "{tr(\"expires_at\")}" }
                                            th { "" }
                                        }
                                    }
                                    tbody {
                                        for item in items {
                                            KeyRow {
                                                key: "{item.id}",
                                                item,
                                                on_revoke: move |id| {
                                                    let Some(actor) = state.actor() else {
                                                        return;
                                                    };
                                                    match stock_authorization::revoke(&actor, &services().db, id) {
                                                        Ok(()) => refresh += 1,
                                                        Err(failure) => generation_error.set(Some(tr(&failure.key))),
                                                    }
                                                },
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
        if let Some(data) = purchase_receipt.read().clone() {
            PurchaseReceiptModal {
                data,
                on_close: move |_| purchase_receipt.set(None),
            }
        }
    }
}

#[component]
fn KeyRow(item: StockAuthorizationKey, on_revoke: EventHandler<i64>) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |text: &str| crate::i18n::t(lang, text);
    let key = item;
    let (status, tone) = if key.used_at.is_some() {
        ("used", "success")
    } else if key.revoked_at.is_some() {
        ("revoked", "danger")
    } else if key.expires_at <= crate::platform::clock::now_ms() {
        ("expired", "neutral")
    } else {
        ("active", "info")
    };
    rsx! {
        tr { key: "{key.id}",
            td { dir: "ltr", "#{key.id}" }
            td { "{key.cashier_id}" }
            td {
                div { dir: "ltr", "{key.used_count} / {key.max_uses}" }
                div { class: "muted small", dir: "ltr", "{key.used_lines} / {key.used_quantity}" }
                if let Some(names) = &key.used_products {
                    div { class: "muted small", "{names}" }
                }
            }
            td {
                Badge { label: tr(status), tone: Some(tone.to_string()) }
            }
            td { dir: "ltr", "{format_datetime(key.expires_at)}" }
            td {
                if status == "active" {
                    button {
                        class: "btn btn-ghost btn-sm danger-text",
                        r#type: "button",
                        onclick: {
                            let id = key.id;
                            move |_| on_revoke.call(id)
                        },
                        "{tr(\"stock_key_revoke\")}"
                    }
                }
            }
        }
    }
}
