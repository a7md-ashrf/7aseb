use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::receipt::{ReceiptData, ReceiptModal};
use crate::components::ui::{
    ConfirmDialog, EmptyState, FieldError, Icon, Modal, MoneyText, Spinner,
};
use crate::data::db::Db;
use crate::domain::errors::AppResult;
use crate::domain::product::Product;
use crate::domain::sale::{quote, Cart, CartLine, CheckoutRequest, PaymentMethod, SaleDetail};
use crate::i18n::Language;
use crate::services::checkout::{self, CartNoticeKind};
use crate::services::{catalog, services};

const LOGO: Asset = asset!("/assets/7-logo.png");

fn focus_search() {
    let _ = document::eval(
        "setTimeout(() => { const el = document.getElementById('sell-search'); if (el) { el.focus(); el.select(); } }, 0);",
    );
}

/// The single source of truth for what the sell-page grid shows. Keyboard
/// navigation and Enter must resolve through this same function, otherwise a
/// stale async result can highlight one product while Enter adds another.
fn resolve_sale_items(db: &Db, text: &str, category_id: Option<i64>) -> AppResult<Vec<Product>> {
    if text.trim().is_empty() {
        catalog::browse_for_sale(db, category_id, 48)
    } else {
        catalog::search_for_sale(db, text.trim())
    }
}

fn add_to_cart(state: &mut AppState, product: &Product, quantity: i64) -> Result<(), String> {
    if !product.is_active {
        return Err("error.product_inactive".to_string());
    }
    if product.stock_qty <= 0 {
        return Err("error.insufficient_stock".to_string());
    }
    let existing = state
        .cart
        .read()
        .lines
        .iter()
        .find(|line| line.product_id == product.id)
        .map(|line| line.quantity)
        .unwrap_or(0);
    if existing + quantity > product.stock_qty {
        return Err("error.insufficient_stock".to_string());
    }
    state
        .cart
        .with_mut(|cart| cart.add(checkout::line_for(product, quantity)));
    Ok(())
}

fn notice_text(lang: Language, notice: &checkout::CartNotice) -> String {
    let name = notice.product_name.clone();
    match notice.kind {
        CartNoticeKind::Removed => format!("{}: {}", crate::i18n::t(lang, "product_removed"), name),
        CartNoticeKind::QuantityReduced => format!(
            "{}: {} ({} ← {})",
            crate::i18n::t(lang, "quantity_reduced"),
            name,
            notice.new_value,
            notice.old_value
        ),
        CartNoticeKind::PriceChanged => format!(
            "{}: {} ({} ← {})",
            crate::i18n::t(lang, "price_changed"),
            name,
            crate::domain::money::format_minor(notice.new_value),
            crate::domain::money::format_minor(notice.old_value)
        ),
    }
}

#[component]
pub fn SellPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let settings = state.settings.read().clone();

    let mut query = use_signal(String::new);
    let mut category = use_signal(|| Option::<i64>::None);
    let mut selected = use_signal(|| 0usize);
    let mut show_payment = use_signal(|| false);
    let mut show_held = use_signal(|| false);
    let mut show_clear = use_signal(|| false);
    let mut receipt = use_signal(|| Option::<SaleDetail>::None);
    let mut payment_method = use_signal(|| PaymentMethod::Cash);
    let mut cash_received = use_signal(String::new);
    let mut payment_error = use_signal(|| Option::<String>::None);
    let mut notices = use_signal(Vec::<String>::new);
    let mut processing = use_signal(|| false);

    let categories =
        use_resource(move || async move { catalog::list_categories(&services().db, false) });

    let mut results = use_resource(move || async move {
        let text = query.read().clone();
        let selected_category = *category.read();
        let db = services().db.clone();
        let text_for_task = text.clone();
        let result = tokio::task::spawn_blocking(move || {
            resolve_sale_items(&db, &text_for_task, selected_category)
        })
        .await;
        match result {
            Ok(value) => value,
            Err(error) => Err(crate::domain::errors::err_detail(
                "error.database",
                error.to_string(),
            )),
        }
    });

    let cart = state.cart.read().clone();
    let priced = quote(&cart, settings.tax_config());
    let cart_quantity = cart.total_quantity();
    let cart_is_empty = cart.lines.is_empty();
    let held_count = state.held_sales.read().len();

    let mut add_selected = move || {
        // Barcode scanners type and send Enter within milliseconds, faster
        // than the async search resource settles. Resolve synchronously so
        // Enter and the arrow keys always use the same, current item list.
        let items =
            match resolve_sale_items(&services().db, &query.read().clone(), *category.read()) {
                Ok(items) => items,
                Err(failure) => {
                    state.fail(&failure.key);
                    return;
                }
            };
        if items.is_empty() {
            state.fail("scan_unknown");
            return;
        }
        let index = (*selected.read()).min(items.len().saturating_sub(1));
        let product = items[index].clone();
        // AUD-10: keyboard cannot land on / add an out-of-stock card.
        if product.is_out_of_stock() {
            return;
        }
        match add_to_cart(&mut state, &product, 1) {
            Ok(()) => {
                query.set(String::new());
                selected.set(0);
                notices.set(Vec::new());
                focus_search();
            }
            Err(key) => state.fail(&key),
        }
    };

    let on_search_key = move |event: KeyboardEvent| match event.key() {
        Key::Enter => {
            event.prevent_default();
            add_selected();
        }
        Key::ArrowDown | Key::ArrowUp => {
            event.prevent_default();
            let Ok(items) =
                resolve_sale_items(&services().db, &query.read().clone(), *category.read())
            else {
                return;
            };
            // AUD-10: skip disabled (out-of-stock) cards.
            let order: Vec<usize> = items
                .iter()
                .enumerate()
                .filter(|(_, p)| !p.is_out_of_stock())
                .map(|(i, _)| i)
                .collect();
            if order.is_empty() {
                selected.set(0);
                return;
            }
            let current = *selected.read();
            let pos = order.iter().position(|&i| i == current).unwrap_or(0);
            let next_pos = if event.key() == Key::ArrowDown {
                (pos + 1).min(order.len() - 1)
            } else {
                pos.saturating_sub(1)
            };
            selected.set(order[next_pos]);
        }
        Key::Escape if !query.read().is_empty() => {
            query.set(String::new());
        }
        _ => {}
    };

    let mut add_product = move |product: Product| match add_to_cart(&mut state, &product, 1) {
        Ok(()) => {
            notices.set(Vec::new());
            focus_search();
        }
        Err(key) => state.fail(&key),
    };

    let mut change_quantity = move |product_id: i64, quantity: i64| {
        let stock = state
            .cart
            .read()
            .lines
            .iter()
            .find(|line| line.product_id == product_id)
            .map(|line| line.stock_available)
            .unwrap_or(0);
        if quantity > stock {
            state.fail("error.insufficient_stock");
            return;
        }
        state
            .cart
            .with_mut(|cart| cart.set_quantity(product_id, quantity));
        notices.set(Vec::new());
    };

    let mut open_payment = move || {
        if state.cart.read().lines.is_empty() {
            state.fail("error.cart_empty");
            return;
        }
        let total = quote(&state.cart.read(), state.settings.read().tax_config()).total_minor;
        cash_received.set(crate::domain::money::format_minor(total));
        payment_method.set(PaymentMethod::Cash);
        payment_error.set(None);
        notices.set(Vec::new());
        show_payment.set(true);
    };

    let mut confirm_payment = move || {
        if *processing.read() {
            return;
        }
        payment_error.set(None);
        let current_cart = state.cart.read().clone();
        match checkout::revalidate(&services().db, &current_cart) {
            Ok(validation) => {
                if !validation.notices.is_empty() {
                    let messages = validation
                        .notices
                        .iter()
                        .map(|notice| notice_text(lang, notice))
                        .collect::<Vec<_>>();
                    notices.set(messages);
                    state.cart.set(validation.cart);
                    payment_error.set(Some(tr("cart_changed").to_string()));
                    return;
                }
                let method = *payment_method.read();
                let settings_now = state.settings.read().clone();
                let due_total = quote(&validation.cart, settings_now.tax_config()).total_minor;
                let received = if method == PaymentMethod::Cash {
                    match crate::domain::money::parse_amount(&cash_received.read()) {
                        Some(amount) if amount.minor() >= due_total => Some(amount.minor()),
                        Some(_) => {
                            payment_error.set(Some(tr("error.cash_insufficient").to_string()));
                            return;
                        }
                        None => {
                            payment_error.set(Some(tr("error.invalid_amount").to_string()));
                            return;
                        }
                    }
                } else {
                    None
                };
                let Some(actor) = state.actor() else {
                    payment_error.set(Some(tr("login_required").to_string()));
                    return;
                };
                processing.set(true);
                let request = CheckoutRequest {
                    cart: validation.cart,
                    payment_method: method,
                    cash_received_minor: received,
                };
                let result = checkout::checkout(&actor, &services().db, &request);
                processing.set(false);
                match result {
                    Ok(detail) => {
                        state.cart.set(Cart::default());
                        state.ok("sale_completed");
                        show_payment.set(false);
                        notices.set(Vec::new());
                        receipt.set(Some(detail));
                        results.restart();
                        focus_search();
                        if settings_now.receipt_print_automatically {
                            crate::platform::print::print();
                        }
                    }
                    Err(error) => {
                        payment_error.set(Some(tr(&error.key).to_string()));
                        results.restart();
                    }
                }
            }
            Err(error) => payment_error.set(Some(tr(&error.key).to_string())),
        }
    };

    let mut toggle_category = move |id: Option<i64>| {
        if *category.read() == id {
            category.set(None);
        } else {
            category.set(id);
        }
        query.set(String::new());
        selected.set(0);
        focus_search();
    };

    let receipt_for_modal = receipt.read().clone();
    rsx! {
        div {
            class: "sell-root",
            // AUD-10: key handling on a root wrapper so Escape/F4/F9 work
            // inside modals (which are siblings of `sell-layout`).
            onkeydown: move |event: KeyboardEvent| {
                // Any open modal suppresses F4/F9 shortcuts.
                let any_modal_open = *show_payment.read()
                    || *show_held.read()
                    || *show_clear.read()
                    || receipt.read().is_some();
                match event.key() {
                    Key::F2 => {
                        event.prevent_default();
                        focus_search();
                    }
                    Key::F4 => {
                        event.prevent_default();
                        if !any_modal_open && !state.cart.read().lines.is_empty() {
                            let total = quote(&state.cart.read(), state.settings.read().tax_config()).total_minor;
                            notices.set(Vec::new());
                            show_payment.set(true);
                            cash_received.set(crate::domain::money::format_minor(total));
                            payment_method.set(PaymentMethod::Cash);
                            payment_error.set(None);
                        }
                    }
                    Key::F9 => {
                        event.prevent_default();
                        if !any_modal_open && !state.cart.read().lines.is_empty() {
                            let current = state.cart.read().clone();
                            state.held_sales.with_mut(|held| held.push(current));
                            state.cart.set(Cart::default());
                            notices.set(Vec::new());
                            state.ok("hold_sale");
                            focus_search();
                        }
                    }
                    Key::Escape => {
                        if *show_payment.read() { show_payment.set(false); }
                        if *show_held.read() { show_held.set(false); }
                        if *show_clear.read() { show_clear.set(false); }
                        if receipt.read().is_some() { receipt.set(None); focus_search(); }
                    }
                    _ => {}
                }
            },
            div { class: "sell-layout",
            div { class: "sell-main",
                div { class: "sell-search-row",
                    div { class: "search-box",
                        span { class: "search-icon", Icon { name: "search", size: 20 } }
                        input {
                            id: "sell-search",
                            "data-testid": "sell-search",
                            r#type: "text",
                            class: "search-input",
                            placeholder: "{tr(\"search_placeholder\")}",
                            value: "{query}",
                            autofocus: true,
                            autocomplete: "off",
                            oninput: move |event| {
                                query.set(event.value());
                                selected.set(0);
                            },
                            onkeydown: on_search_key,
                        }
                        span { class: "search-kbd", "F2" }
                    }
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        disabled: held_count == 0,
                        onclick: move |_| show_held.set(true),
                        "{tr(\"held_sales\")}"
                        if held_count > 0 {
                            span { class: "count-pill", dir: "ltr", "{held_count}" }
                        }
                    }
                }

                div { class: "category-chips",
                    button {
                        class: if category.read().is_none() { "chip active" } else { "chip" },
                        r#type: "button",
                        onclick: move |_| toggle_category(None),
                        "{tr(\"all\")}"
                    }
                    if let Some(Ok(list)) = categories() {
                        for item in list {
                            button {
                                key: "{item.id}",
                                class: if *category.read() == Some(item.id) { "chip active" } else { "chip" },
                                r#type: "button",
                                onclick: move |_| toggle_category(Some(item.id)),
                                "{item.name}"
                                span { class: "chip-count", dir: "ltr", "{item.product_count}" }
                            }
                        }
                    }
                }

                match results() {
                    None => rsx! { Spinner { label: Some(tr("loading").to_string()) } },
                    Some(Err(error)) => rsx! {
                        EmptyState {
                            title: tr(&error.key).to_string(),
                            hint: error.detail.clone(),
                            icon: Some("alert-circle".to_string()),
                        }
                    },
                    Some(Ok(items)) => {
                        if items.is_empty() {
                            rsx! {
                                EmptyState {
                                    title: tr("no_products_found").to_string(),
                                    hint: Some(tr("search_hint").to_string()),
                                    icon: Some("search".to_string()),
                                }
                            }
                        } else {
                            rsx! {
                                div { class: "product-grid",
                                    for (index, product) in items.iter().enumerate() {
                                        {
                                            let product = product.clone();
                                            let disabled = product.is_out_of_stock();
                                            let selected_card = index == *selected.read();
                                            let image = product.image_data_url.clone();
                                            rsx! {
                                                button {
                                                    key: "{product.id}",
                                                    r#type: "button",
                                                    class: if disabled { "product-card disabled" } else if selected_card { "product-card selected" } else { "product-card" },
                                                    disabled,
                                                    onclick: move |_| add_product(product.clone()),
                                                    div { class: "product-thumb",
                                                        if let Some(image) = image {
                                                            img { src: "{image}", alt: "{product.name}" }
                                                        } else {
                                                            img { src: LOGO, alt: "{product.name}", class: "product-placeholder-logo" }
                                                        }
                                                        if product.is_out_of_stock() {
                                                            span { class: "stock-badge out", "{tr(\"out_of_stock\")}" }
                                                        } else if product.is_low_stock() {
                                                            span { class: "stock-badge low", "{tr(\"low_stock\")}" }
                                                        } else {
                                                            span { class: "stock-badge", dir: "ltr", "{product.stock_qty}" }
                                                        }
                                                    }
                                                    div { class: "product-card-body",
                                                        strong { class: "product-name", "{product.name}" }
                                                        span { class: "product-category muted small",
                                                            {product.category_name.clone().unwrap_or_default()}
                                                        }
                                                        div { class: "product-card-foot",
                                                            MoneyText { minor: product.effective_price_minor(), symbol: symbol.clone() }
                                                            if product.discount_price_minor.is_some() {
                                                                span { class: "old-price", dir: "ltr", "{crate::domain::money::format_minor(product.price_minor)}" }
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

            aside { class: "cart-panel",
                div { class: "cart-head",
                    div {
                        h2 { "{tr(\"nav.sell\")}" }
                        span { class: "muted small", "{cart_quantity} {tr(\"quantity\")}" }
                    }
                    div { class: "row gap-xs",
                        button {
                            class: "icon-btn",
                            r#type: "button",
                            title: "{tr(\"hold_sale\")}",
                            disabled: cart_is_empty,
                            onclick: move |_| {
                                let current = state.cart.read().clone();
                                if current.lines.is_empty() { return; }
                                state.held_sales.with_mut(|held| held.push(current));
                                state.cart.set(Cart::default());
                                state.ok("hold_sale");
                                focus_search();
                            },
                            Icon { name: "pause", size: 16 }
                        }
                        button {
                            class: "icon-btn danger",
                            r#type: "button",
                            title: "{tr(\"clear_cart\")}",
                            disabled: cart_is_empty,
                            onclick: move |_| show_clear.set(true),
                            Icon { name: "trash-2", size: 16 }
                        }
                    }
                }

                if cart_is_empty {
                    EmptyState {
                        title: tr("cart_empty").to_string(),
                        hint: Some(tr("cart_empty_hint").to_string()),
                        icon: Some("shopping-cart".to_string()),
                    }
                } else {
                    div { class: "cart-lines",
                        for line in cart.lines.iter() {
                            CartRow {
                                key: "{line.product_id}",
                                line: line.clone(),
                                symbol: symbol.clone(),
                                on_change: move |(id, qty)| change_quantity(id, qty),
                            }
                        }
                    }
                }

                div { class: "cart-summary",
                    div { class: "summary-row",
                        span { "{tr(\"subtotal\")}" }
                        MoneyText { minor: priced.gross_subtotal_minor(), symbol: symbol.clone() }
                    }
                    if priced.discount_total_minor > 0 {
                        div { class: "summary-row muted",
                            span { "{tr(\"discount\")}" }
                            MoneyText { minor: -priced.discount_total_minor, symbol: symbol.clone() }
                        }
                    }
                    if settings.tax_enabled && priced.tax_total_minor > 0 {
                        div { class: "summary-row muted",
                            span { "{tr(\"tax\")}" }
                            MoneyText { minor: priced.tax_total_minor, symbol: symbol.clone() }
                        }
                    }
                    div { class: "summary-row total",
                        span { "{tr(\"total\")}" }
                        MoneyText { minor: priced.total_minor, symbol: symbol.clone() }
                    }
                    button {
                        class: "btn btn-primary btn-block btn-xl",
                        r#type: "button",
                        "data-testid": "pay-btn",
                        disabled: cart_is_empty,
                        onclick: move |_| open_payment(),
                        "{tr(\"pay\")}"
                        span { class: "kbd-hint", "F4" }
                    }
                }
            }
        }

        if *show_payment.read() {
            Modal {
                title: tr("payment").to_string(),
                on_close: move |_| show_payment.set(false),
                footer: rsx! {
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        onclick: move |_| show_payment.set(false),
                        "{tr(\"cancel\")}"
                    }
                    button {
                        class: "btn btn-primary btn-lg",
                        r#type: "button",
                        disabled: *processing.read(),
                        onclick: move |_| confirm_payment(),
                        if *processing.read() { "{tr(\"loading\")}" } else { "{tr(\"complete\")}" }
                    }
                },
                div { class: "payment-body",
                    div { class: "payment-total",
                        span { "{tr(\"total\")}" }
                        MoneyText { minor: priced.total_minor, symbol: symbol.clone() }
                    }
                    div { class: "segmented",
                        button {
                            class: if *payment_method.read() == PaymentMethod::Cash { "active" } else { "" },
                            r#type: "button",
                            onclick: move |_| payment_method.set(PaymentMethod::Cash),
                            "{tr(\"cash\")}"
                        }
                        button {
                            class: if *payment_method.read() == PaymentMethod::Card { "active" } else { "" },
                            r#type: "button",
                            onclick: move |_| payment_method.set(PaymentMethod::Card),
                            "{tr(\"card\")}"
                        }
                    }
                    if *payment_method.read() == PaymentMethod::Cash {
                        label { class: "field",
                            span { "{tr(\"cash_received\")}" }
                            input {
                                r#type: "text",
                                inputmode: "decimal",
                                dir: "ltr",
                                class: "amount-input",
                                value: "{cash_received}",
                                oninput: move |event| cash_received.set(event.value()),
                            }
                        }
                        div { class: "quick-cash",
                            button {
                                class: "btn btn-secondary btn-sm",
                                r#type: "button",
                                onclick: move |_| cash_received.set(crate::domain::money::format_minor(priced.total_minor)),
                                "{tr(\"amount\")}: {crate::domain::money::format_minor(priced.total_minor)}"
                            }
                            for denomination in [5000i64, 10000, 20000, 50000, 100000] {
                                button {
                                    key: "{denomination}",
                                    class: "btn btn-secondary btn-sm",
                                    r#type: "button",
                                    onclick: move |_| cash_received.set(crate::domain::money::format_minor(denomination)),
                                    "{crate::domain::money::format_minor(denomination)}"
                                }
                            }
                        }
                        {
                            let received = crate::domain::money::parse_amount(&cash_received.read())
                                .map(|amount| amount.minor())
                                .unwrap_or(0);
                            let change = checkout::change_for(priced.total_minor, received);
                            rsx! {
                                div { class: "change-row",
                                    span { "{tr(\"change_due\")}" }
                                    MoneyText { minor: change.minor(), symbol: symbol.clone() }
                                }
                            }
                        }
                    } else {
                        p { class: "muted small", "{tr(\"card_refund_note\")}" }
                    }
                    if !notices.read().is_empty() {
                        div { class: "callout warning",
                            strong { "{tr(\"cart_changed\")}" }
                            ul {
                                for notice in notices.read().iter() {
                                    li { "{notice}" }
                                }
                            }
                        }
                    }
                    FieldError { message: payment_error.read().clone() }
                }
            }
        }

        if *show_held.read() {
            Modal {
                title: tr("held_sales").to_string(),
                on_close: move |_| show_held.set(false),
                div { class: "stack",
                    p { class: "warning-note", "{tr(\"held_warning\")}" }
                    if state.held_sales.read().is_empty() {
                        EmptyState {
                            title: tr("hold_empty").to_string(),
                            icon: Some("pause".to_string()),
                        }
                    } else {
                        for (index, held) in state.held_sales.read().iter().cloned().enumerate() {
                            div { key: "{index}", class: "held-row",
                                div {
                                    strong { "#{index + 1}" }
                                    span { class: "muted small", "{held.total_quantity()} {tr(\"quantity\")}" }
                                }
                                div { class: "row gap-sm",
                                    span { class: "held-total", dir: "ltr",
                                        "{crate::domain::money::format_minor(quote(&held, settings.tax_config()).total_minor)}"
                                    }
                                    button {
                                        class: "btn btn-secondary btn-sm",
                                        r#type: "button",
                                        onclick: move |_| {
                                            let current = state.cart.read().clone();
                                            state.held_sales.with_mut(|list| {
                                                list.remove(index);
                                                if !current.lines.is_empty() {
                                                    list.push(current.clone());
                                                }
                                            });
                                            state.cart.set(held.clone());
                                            show_held.set(false);
                                            focus_search();
                                        },
                                        "{tr(\"resume\")}"
                                    }
                                    button {
                                        class: "icon-btn danger",
                                        r#type: "button",
                                        onclick: move |_| {
                                            state.held_sales.with_mut(|list| { list.remove(index); });
                                        },
                                        Icon { name: "trash-2", size: 16 }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if *show_clear.read() {
            ConfirmDialog {
                title: tr("clear_cart").to_string(),
                message: tr("are_you_sure").to_string(),
                confirm_label: tr("clear_cart").to_string(),
                danger: true,
                on_confirm: move |_| {
                    state.cart.set(Cart::default());
                    notices.set(Vec::new());
                    show_clear.set(false);
                    focus_search();
                },
                on_cancel: move |_| show_clear.set(false),
            }
        }

        if let Some(detail) = receipt_for_modal {
            ReceiptModal {
                data: ReceiptData::Sale(detail),
                on_close: move |_| {
                    receipt.set(None);
                    focus_search();
                },
            }
        }
        }
    }
}

#[component]
fn CartRow(line: CartLine, symbol: String, on_change: EventHandler<(i64, i64)>) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let product_id = line.product_id;
    let quantity = line.quantity;
    let line_total = line
        .unit_price_minor
        .checked_mul(line.quantity)
        .unwrap_or(i64::MAX);
    rsx! {
        div { class: "cart-line",
            div { class: "cart-line-info",
                strong { "{line.name}" }
                span { class: "muted small",
                    MoneyText { minor: line.unit_price_minor, symbol: symbol.clone() }
                }
            }
            div { class: "qty-stepper",
                button {
                    class: "qty-btn",
                    r#type: "button",
                    aria_label: "decrease",
                    onclick: move |_| on_change.call((product_id, quantity.saturating_sub(1))),
                    Icon { name: "minus", size: 14 }
                }
                span { class: "qty-value", dir: "ltr", "{quantity}" }
                button {
                    class: "qty-btn",
                    r#type: "button",
                    aria_label: "increase",
                    onclick: move |_| on_change.call((product_id, quantity.saturating_add(1))),
                    Icon { name: "plus", size: 14 }
                }
            }
            div { class: "cart-line-total", MoneyText { minor: line_total, symbol: symbol.clone() } }
            button {
                class: "icon-btn danger small",
                r#type: "button",
                aria_label: "{tr(\"remove\")}",
                onclick: move |_| on_change.call((product_id, 0)),
                Icon { name: "trash-2", size: 14 }
            }
        }
    }
}
