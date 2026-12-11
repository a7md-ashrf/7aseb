use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{
    Badge, ConfirmDialog, EmptyState, FieldError, Icon, Modal, MoneyText, PageHeader, Spinner,
};
use crate::data::products::ProductFilter;
use crate::domain::product::{NewProduct, Product, ProductEdit};
use crate::routes::Route;
use crate::services::{catalog, services};

const LOGO: Asset = asset!("/assets/7-logo.png");

#[derive(Clone, PartialEq)]
struct Draft {
    name: String,
    sku: String,
    barcode: String,
    description: String,
    category_id: Option<i64>,
    price: String,
    discount: String,
    cost: String,
    reorder: String,
    initial_stock: String,
    is_active: bool,
}

impl Draft {
    fn new() -> Self {
        Self {
            name: String::new(),
            sku: String::new(),
            barcode: String::new(),
            description: String::new(),
            category_id: None,
            price: String::new(),
            discount: String::new(),
            cost: String::new(),
            reorder: String::new(),
            initial_stock: String::new(),
            is_active: true,
        }
    }

    fn from_product(product: &Product) -> Self {
        Self {
            name: product.name.clone(),
            sku: product.sku.clone(),
            barcode: product.barcode.clone().unwrap_or_default(),
            description: product.description.clone(),
            category_id: product.category_id,
            price: crate::domain::money::format_minor(product.price_minor),
            discount: product
                .discount_price_minor
                .map(crate::domain::money::format_minor)
                .unwrap_or_default(),
            cost: crate::domain::money::format_minor(product.cost_minor),
            reorder: product.reorder_level.to_string(),
            initial_stock: product.stock_qty.to_string(),
            is_active: product.is_active,
        }
    }
}

fn parse_required_amount(value: &str) -> Result<i64, String> {
    match crate::domain::money::parse_amount(value) {
        Some(amount) if amount.minor() > 0 => Ok(amount.minor()),
        Some(_) => Err("error.price_positive".to_string()),
        None => Err("error.invalid_amount".to_string()),
    }
}

fn parse_optional_amount(value: &str) -> Result<Option<i64>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    match crate::domain::money::parse_amount(value) {
        Some(amount) if amount.minor() > 0 => Ok(Some(amount.minor())),
        Some(_) => Err("error.discount_invalid".to_string()),
        None => Err("error.invalid_amount".to_string()),
    }
}

/// Cost parsing (AUD-02): empty -> `None`, explicit `"0"` -> `Some(0)`.
/// `cost_minor` allows zero; `parse_optional_amount` is for discounts (`> 0`).
fn parse_optional_non_negative_amount(value: &str) -> Result<Option<i64>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    match crate::domain::money::parse_amount(value) {
        Some(amount) if amount.minor() >= 0 => Ok(Some(amount.minor())),
        Some(_) => Err("error.negative_value".to_string()),
        None => Err("error.invalid_amount".to_string()),
    }
}

fn parse_non_negative_int(value: &str) -> Result<i64, String> {
    if value.trim().is_empty() {
        return Ok(0);
    }
    value
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|value| *value >= 0)
        .ok_or_else(|| "error.negative_value".to_string())
}

#[component]
pub fn ProductsPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();

    let mut query_input = use_signal(String::new);
    let mut applied_query = use_signal(String::new);
    let mut category_filter = use_signal(|| Option::<i64>::None);
    let mut only_active = use_signal(|| false);
    let mut low_stock_only = use_signal(|| false);
    let tick = use_signal(|| 0u32);
    let mut deactivate_target = use_signal(|| Option::<Product>::None);
    let mut delete_target = use_signal(|| Option::<Product>::None);
    let mut delete_password = use_signal(String::new);
    let mut delete_error = use_signal(|| Option::<String>::None);
    let mut error = use_signal(|| Option::<String>::None);
    let is_admin = state.is_admin();

    let categories = catalog::list_categories(&services().db, true).unwrap_or_default();

    let mut products = use_resource(move || {
        let _ = tick();
        let query = applied_query.read().clone();
        let category = *category_filter.read();
        let active_only = *only_active.read();
        let low = *low_stock_only.read();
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
                        category_id: category,
                        only_active: active_only,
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

    let mut apply_search = move || {
        applied_query.set(query_input.read().trim().to_string());
    };

    let mut toggle_active = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(product) = deactivate_target.read().clone() else {
            return;
        };
        match catalog::set_product_active(&actor, &services().db, product.id, !product.is_active) {
            Ok(()) => {
                deactivate_target.set(None);
                error.set(None);
                if product.is_active {
                    state.ok("product_deactivated");
                } else {
                    state.ok("product_activated");
                }
                products.restart();
            }
            Err(failure) => {
                deactivate_target.set(None);
                error.set(Some(tr(&failure.key).to_string()));
            }
        }
    };

    let delete_value = delete_target.read().clone();
    let mut confirm_delete = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(product) = delete_target.read().clone() else {
            return;
        };
        let password = delete_password.read().clone();
        match catalog::delete_product(
            &actor,
            &services().db,
            services().hasher.as_ref(),
            &password,
            product.id,
            "Deleted by administrator",
        ) {
            Ok(()) => {
                delete_target.set(None);
                delete_password.set(String::new());
                delete_error.set(None);
                state.ok("deleted_product");
                products.restart();
            }
            Err(failure) => delete_error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let toggle_value = deactivate_target.read().clone();
    let header_actions = if is_admin {
        rsx! {
            Link { to: Route::ProductNew {}, class: "btn btn-primary", "{tr(\"new_product\")}" }
        }
    } else {
        rsx! {}
    };
    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("nav.products").to_string(),
                subtitle: Some(tr("products_total").to_string()),
                actions: header_actions,
            }

            section { class: "card filter-bar",
                div { class: "row gap-sm wrap",
                    label { class: "field grow",
                        span { "{tr(\"search\")}" }
                        input {
                            r#type: "text",
                            placeholder: "{tr(\"search_products\")}",
                            value: "{query_input}",
                            oninput: move |event| query_input.set(event.value()),
                            onkeydown: move |event: KeyboardEvent| {
                                if event.key() == Key::Enter {
                                    event.prevent_default();
                                    apply_search();
                                }
                            },
                        }
                    }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| apply_search(),
                        "{tr(\"search\")}"
                    }
                }
                div { class: "row gap-md wrap filter-toggles",
                    label { class: "field",
                        span { "{tr(\"category\")}" }
                        select {
                            value: category_filter.read().as_ref().map(|id| id.to_string()).unwrap_or_default(),
                            onchange: move |event| {
                                category_filter.set(event.value().parse::<i64>().ok());
                            },
                            option { value: "", "{tr(\"all_categories\")}" }
                            for category in categories.iter() {
                                option {
                                    key: "{category.id}",
                                    value: "{category.id}",
                                    "{category.name}"
                                }
                            }
                        }
                    }
                    label { class: "check-row",
                        input {
                            r#type: "checkbox",
                            checked: *only_active.read(),
                            onchange: move |event| only_active.set(event.checked()),
                        }
                        span { "{tr(\"active_only\")}" }
                    }
                    label { class: "check-row",
                        input {
                            r#type: "checkbox",
                            checked: *low_stock_only.read(),
                            onchange: move |event| low_stock_only.set(event.checked()),
                        }
                        span { "{tr(\"low_stock_only\")}" }
                    }
                    button {
                        class: "btn btn-ghost btn-sm",
                        r#type: "button",
                        onclick: move |_| {
                            query_input.set(String::new());
                            applied_query.set(String::new());
                            category_filter.set(None);
                            only_active.set(false);
                            low_stock_only.set(false);
                        },
                        "{tr(\"clear_filters\")}"
                    }
                }
                FieldError { message: error.read().clone() }
            }

            match products() {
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
                                title: tr("no_products_found").to_string(),
                                hint: Some(tr("new_product").to_string()),
                                icon: Some("package".to_string()),
                            }
                        }
                    } else {
                        rsx! {
                            div { class: "table-wrap",
                                table { class: "data-table products-table",
                                    thead {
                                        tr {
                                            th { "{tr(\"product_name\")}" }
                                            th { "{tr(\"sku\")}" }
                                            th { "{tr(\"category\")}" }
                                            th { "{tr(\"price\")}" }
                                            th { "{tr(\"cost\")}" }
                                            th { "{tr(\"stock\")}" }
                                            th { "{tr(\"status\")}" }
                                            th { "{tr(\"actions\")}" }
                                        }
                                    }
                                    tbody {
                                        for product in items.iter().cloned() {
                                            {
                                                let edit_id = product.id;
                                                let toggle_product = product.clone();
                                                let delete_product_target = product.clone();
                                                let stock_class = if product.stock_qty <= 0 {
                                                    "stock-pill out"
                                                } else if product.is_low_stock() {
                                                    "stock-pill low"
                                                } else {
                                                    "stock-pill"
                                                };
                                                rsx! {
                                                    tr { key: "{product.id}", class: if product.is_active { "" } else { "row-inactive" },
                                                        td {
                                                            div { class: "product-cell",
                                                                div { class: "product-thumb small",
                                                                    if let Some(image) = product.image_data_url.clone() {
                                                                        img { src: "{image}", alt: "{product.name}" }
                                                                    } else {
                                                                        img {
                                                                            src: LOGO,
                                                                            alt: "{product.name}",
                                                                            class: "product-placeholder-logo",
                                                                        }
                                                                    }
                                                                }
                                                                div {
                                                                    strong { "{product.name}" }
                                                                    if let Some(barcode) = &product.barcode {
                                                                        div { class: "muted small", dir: "ltr", "{barcode}" }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                        td { dir: "ltr", "{product.sku}" }
                                                        td { {product.category_name.clone().unwrap_or_else(|| "—".to_string())} }
                                                        td {
                                                            if product.discount_price_minor.is_some() {
                                                                div {
                                                                    MoneyText {
                                                                        minor: product.effective_price_minor(),
                                                                        symbol: symbol.clone(),
                                                                    }
                                                                }
                                                                div { class: "muted small old-price", dir: "ltr",
                                                                    "{crate::domain::money::format_minor(product.price_minor)}"
                                                                }
                                                            } else {
                                                                MoneyText { minor: product.price_minor, symbol: symbol.clone() }
                                                            }
                                                        }
                                                        td { dir: "ltr", "{crate::domain::money::format_minor(product.cost_minor)}" }
                                                        td {
                                                            span { class: stock_class, dir: "ltr", "{product.stock_qty}" }
                                                            div { class: "muted small", "{tr(\"reorder_level\")}: {product.reorder_level}" }
                                                        }
                                                        td {
                                                            if product.is_active {
                                                                Badge {
                                                                    label: tr("active").to_string(),
                                                                    tone: Some("success".to_string()),
                                                                }
                                                            } else {
                                                                Badge {
                                                                    label: tr("inactive").to_string(),
                                                                    tone: Some("neutral".to_string()),
                                                                }
                                                            }
                                                        }
                                                        td {
                                                            div { class: "row gap-xs",
                                                                if is_admin {
                                                                    Link {
                                                                        to: Route::ProductEdit { id: edit_id },
                                                                        class: "btn btn-ghost btn-sm",
                                                                        Icon { name: "pencil", size: 14 }
                                                                        "{tr(\"edit\")}"
                                                                    }
                                                                    button {
                                                                        class: if toggle_product.is_active { "btn btn-ghost btn-sm danger-text" } else { "btn btn-ghost btn-sm" },
                                                                        r#type: "button",
                                                                        onclick: move |_| deactivate_target.set(Some(toggle_product.clone())),
                                                                        if toggle_product.is_active {
                                                                            "{tr(\"deactivate\")}"
                                                                        } else {
                                                                            "{tr(\"activate\")}"
                                                                        }
                                                                    }
                                                                    button {
                                                                        class: "btn btn-ghost btn-sm danger-text",
                                                                        r#type: "button",
                                                                        onclick: move |_| {
                                                                            delete_password.set(String::new());
                                                                            delete_error.set(None);
                                                                            delete_target.set(Some(delete_product_target.clone()));
                                                                        },
                                                                        "{tr(\"product_delete\")}"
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

        if let Some(product) = toggle_value {
            ConfirmDialog {
                title: if product.is_active { tr("deactivate").to_string() } else { tr("activate").to_string() },
                message: if product.is_active { tr("confirm_deactivate").to_string() } else { tr("are_you_sure").to_string() },
                confirm_label: if product.is_active { tr("deactivate").to_string() } else { tr("activate").to_string() },
                danger: product.is_active,
                on_confirm: move |_| toggle_active(),
                on_cancel: move |_| deactivate_target.set(None),
            }
        }
        if let Some(product) = delete_value {
            Modal {
                title: tr("product_delete").to_string(),
                on_close: move |_| delete_target.set(None),
                div { class: "page-stack",
                    p { "{product.name} ({product.sku})" }
                    div { class: "callout warning", "{tr(\"product_delete_warning\")}" }
                    label { class: "field",
                        span { "{tr(\"current_password\")}" }
                        input {
                            r#type: "password",
                            value: "{delete_password}",
                            oninput: move |event| delete_password.set(event.value()),
                        }
                    }
                    FieldError { message: delete_error.read().clone() }
                    div { class: "row gap-sm",
                        button {
                            class: "btn btn-secondary",
                            r#type: "button",
                            onclick: move |_| delete_target.set(None),
                            "{tr(\"cancel\")}"
                        }
                        button {
                            class: "btn btn-danger",
                            r#type: "button",
                            onclick: move |_| confirm_delete(),
                            "{tr(\"product_delete\")}"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ProductFormPage(#[props(default)] product_id: Option<i64>) -> Element {
    let mut state = use_context::<AppState>();
    let navigator = use_navigator();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();

    // AUD-11: run the synchronous DB reads once (not on every re-render/keystroke).
    let existing_result =
        use_hook(|| product_id.map(|id| catalog::find_product(&services().db, id)));
    let load_error = existing_result
        .as_ref()
        .and_then(|result| result.as_ref().err())
        .map(|error| error.key.clone());
    let existing = existing_result
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .cloned();

    let mut draft = use_signal(|| {
        existing
            .as_ref()
            .map(Draft::from_product)
            .unwrap_or_else(Draft::new)
    });
    let mut image_bytes = use_signal(|| Option::<Vec<u8>>::None);
    let mut image_preview = use_signal(|| {
        existing
            .as_ref()
            .and_then(|product| product.image_data_url.clone())
    });
    let mut error = use_signal(|| Option::<String>::None);
    let mut busy = use_signal(|| false);
    let mut pay_external = use_signal(|| false);
    let current_category_id = existing.as_ref().and_then(|product| product.category_id);
    let initial_stock_preview = parse_non_negative_int(&draft.read().initial_stock).unwrap_or(0);
    let cost_preview = parse_optional_non_negative_amount(&draft.read().cost)
        .ok()
        .flatten()
        .unwrap_or(0);
    let initial_cost_total = initial_stock_preview
        .checked_mul(cost_preview)
        .unwrap_or(i64::MAX);
    let categories: Vec<_> =
        use_hook(|| catalog::list_categories(&services().db, true).unwrap_or_default())
            .into_iter()
            .filter(|category| category.is_active || Some(category.id) == current_category_id)
            .collect();

    let select_image = move |_| {
        let file = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
            .pick_file();
        let Some(path) = file else {
            return;
        };
        match crate::platform::images::read_file(&path)
            .and_then(|bytes| crate::platform::images::process(&bytes))
        {
            Ok(processed) => {
                image_preview.set(Some(crate::platform::images::data_url(
                    &processed.mime_type,
                    &processed.bytes,
                )));
                image_bytes.set(Some(processed.bytes));
                error.set(None);
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let mut generate_sku = move || {
        if let Ok(sku) = catalog::next_sku(&services().db) {
            draft.with_mut(|draft| draft.sku = sku);
        }
    };

    let mut save = move || {
        if *busy.read() {
            return;
        }
        error.set(None);
        let Some(actor) = state.actor() else {
            return;
        };
        let value = draft.read().clone();
        let price_minor = match parse_required_amount(&value.price) {
            Ok(minor) => minor,
            Err(key) => {
                error.set(Some(tr(&key).to_string()));
                return;
            }
        };
        let discount_price_minor = match parse_optional_amount(&value.discount) {
            Ok(minor) => minor,
            Err(key) => {
                error.set(Some(tr(&key).to_string()));
                return;
            }
        };
        let cost_minor = match parse_optional_non_negative_amount(&value.cost) {
            Ok(Some(minor)) => minor,
            Ok(None) => 0,
            Err(key) => {
                error.set(Some(tr(&key).to_string()));
                return;
            }
        };
        let reorder_level = match parse_non_negative_int(&value.reorder) {
            Ok(level) => level,
            Err(key) => {
                error.set(Some(tr(&key).to_string()));
                return;
            }
        };
        let initial_stock = match parse_non_negative_int(&value.initial_stock) {
            Ok(stock) => stock,
            Err(key) => {
                error.set(Some(tr(&key).to_string()));
                return;
            }
        };
        let initial_payments = if product_id.is_none() && initial_stock > 0 && cost_minor > 0 {
            let total = match initial_stock.checked_mul(cost_minor) {
                Some(total) => total,
                None => {
                    error.set(Some(tr("error.numeric_overflow").to_string()));
                    return;
                }
            };
            vec![crate::domain::treasury::PurchasePayment {
                source_kind: if *pay_external.read() {
                    crate::domain::treasury::PurchaseSourceKind::External
                } else {
                    crate::domain::treasury::PurchaseSourceKind::PosCash
                },
                amount_minor: total,
            }]
        } else {
            Vec::new()
        };
        busy.set(true);
        if let Some(id) = product_id {
            let edit = ProductEdit {
                sku: value.sku,
                barcode: if value.barcode.trim().is_empty() {
                    None
                } else {
                    Some(value.barcode)
                },
                name: value.name,
                description: value.description,
                category_id: value.category_id,
                price_minor,
                discount_price_minor,
                cost_minor,
                reorder_level,
                is_active: value.is_active,
            };
            let result = catalog::update_product(&actor, &services().db, id, edit).and_then(|_| {
                match image_bytes.read().clone() {
                    Some(bytes) => {
                        catalog::set_product_image(&actor, &services().db, id, &bytes).map(|_| ())
                    }
                    None => Ok(()),
                }
            });
            busy.set(false);
            match result {
                Ok(()) => {
                    state.ok("product_saved");
                    navigator.push(Route::Products {});
                }
                Err(failure) => error.set(Some(tr(&failure.key).to_string())),
            }
        } else {
            let new = NewProduct {
                sku: if value.sku.trim().is_empty() {
                    None
                } else {
                    Some(value.sku)
                },
                barcode: if value.barcode.trim().is_empty() {
                    None
                } else {
                    Some(value.barcode)
                },
                name: value.name,
                description: value.description,
                category_id: value.category_id,
                price_minor,
                discount_price_minor,
                cost_minor,
                initial_stock,
                reorder_level,
                is_active: value.is_active,
            };
            let created = if initial_stock > 0 && cost_minor > 0 {
                catalog::create_product_funded(&actor, &services().db, new, &initial_payments)
            } else {
                catalog::create_product(&actor, &services().db, new)
            };
            match created {
                Ok(product) => {
                    let image_failed = match image_bytes.read().clone() {
                        Some(bytes) => {
                            catalog::set_product_image(&actor, &services().db, product.id, &bytes)
                                .is_err()
                        }
                        None => false,
                    };
                    busy.set(false);
                    if image_failed {
                        state.fail("error.image_save");
                    } else {
                        state.ok("product_saved");
                    }
                    navigator.push(Route::Products {});
                }
                Err(failure) => {
                    busy.set(false);
                    error.set(Some(tr(&failure.key).to_string()));
                }
            }
        }
    };

    if let Some(key) = load_error {
        return rsx! {
            EmptyState {
                title: tr(&key).to_string(),
                hint: Some(tr("error.product_missing").to_string()),
                icon: Some("alert-circle".to_string()),
            }
        };
    }

    let title = if existing.is_some() {
        tr("edit_product")
    } else {
        tr("new_product")
    };
    let preview = image_preview.read().clone();

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title,
                subtitle: Some(if existing.is_some() { tr("product_detail") } else { tr("new_product") }),
                actions: rsx! {
                    Link { to: Route::Products {}, class: "btn btn-ghost", "{tr(\"back\")}" }
                },
            }

            div { class: "product-form-layout",
                section { class: "card form-card",
                    div { class: "form-grid",
                        label { class: "field span-2",
                            span { "{tr(\"product_name\")} *" }
                            input {
                                r#type: "text",
                                value: "{draft.read().name}",
                                oninput: move |event| draft.with_mut(|draft| draft.name = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"sku\")}" }
                            div { class: "input-with-button",
                                input {
                                    r#type: "text",
                                    dir: "ltr",
                                    value: "{draft.read().sku}",
                                    placeholder: "{tr(\"generate_sku\")}",
                                    oninput: move |event| draft.with_mut(|draft| draft.sku = event.value()),
                                }
                                button {
                                    class: "btn btn-secondary btn-sm",
                                    r#type: "button",
                                    onclick: move |_| generate_sku(),
                                    "{tr(\"generate_sku\")}"
                                }
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"barcode\")}" }
                            input {
                                r#type: "text",
                                dir: "ltr",
                                value: "{draft.read().barcode}",
                                oninput: move |event| draft.with_mut(|draft| draft.barcode = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"category\")}" }
                            select {
                                value: draft.read().category_id.map(|id| id.to_string()).unwrap_or_default(),
                                onchange: move |event| {
                                    let value = event.value().parse::<i64>().ok();
                                    draft.with_mut(|draft| draft.category_id = value);
                                },
                                option { value: "", "{tr(\"no_data\")}" }
                                for category in categories.iter() {
                                    option {
                                        key: "{category.id}",
                                        value: "{category.id}",
                                        "{category.name}"
                                    }
                                }
                            }
                        }
                        label { class: "field span-2",
                            span { "{tr(\"description\")}" }
                            textarea {
                                rows: 3,
                                value: "{draft.read().description}",
                                oninput: move |event| draft.with_mut(|draft| draft.description = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"price\")} *" }
                            input {
                                r#type: "text",
                                inputmode: "numeric",
                                dir: "ltr",
                                value: "{draft.read().price}",
                                oninput: move |event| draft.with_mut(|draft| draft.price = event.value()),
                            }
                            span { class: "hint", "{tr(\"price_hint\")}" }
                        }
                        label { class: "field",
                            span { "{tr(\"discount_price\")}" }
                            input {
                                r#type: "text",
                                inputmode: "numeric",
                                dir: "ltr",
                                value: "{draft.read().discount}",
                                oninput: move |event| draft.with_mut(|draft| draft.discount = event.value()),
                            }
                            span { class: "hint", "{tr(\"discount_hint\")}" }
                        }
                        label { class: "field",
                            span { "{tr(\"cost\")}" }
                            input {
                                r#type: "text",
                                inputmode: "numeric",
                                dir: "ltr",
                                value: "{draft.read().cost}",
                                oninput: move |event| draft.with_mut(|draft| draft.cost = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"reorder_level\")}" }
                            input {
                                r#type: "number",
                                min: "0",
                                dir: "ltr",
                                value: "{draft.read().reorder}",
                                oninput: move |event| draft.with_mut(|draft| draft.reorder = event.value()),
                            }
                            span { class: "hint", "{tr(\"reorder_hint\")}" }
                        }
                        if product_id.is_none() {
                            label { class: "field",
                                span { "{tr(\"initial_stock\")}" }
                                input {
                                    r#type: "number",
                                    min: "0",
                                    dir: "ltr",
                                    value: "{draft.read().initial_stock}",
                                    oninput: move |event| draft.with_mut(|draft| draft.initial_stock = event.value()),
                                }
                                span { class: "hint", "{tr(\"initial_stock_hint\")}" }
                            }
                            if initial_cost_total > 0 {
                                div { class: "span-2 form-grid",
                                    div { class: "span-2 summary-row",
                                        span { "{tr(\"initial_stock_cost\")}" }
                                        strong { dir: "ltr", "{crate::domain::money::format_minor(initial_cost_total)} {symbol}" }
                                    }
                                    label { class: "check-row span-2",
                                        input {
                                            r#type: "checkbox",
                                            checked: *pay_external.read(),
                                            onchange: move |event| pay_external.set(event.checked()),
                                        }
                                        span { "{tr(\"paid_by_external_cash\")}" }
                                    }
                                }
                            }
                        }
                        label { class: "check-row span-2",
                            input {
                                r#type: "checkbox",
                                checked: draft.read().is_active,
                                onchange: move |event| draft.with_mut(|draft| draft.is_active = event.checked()),
                            }
                            span { "{tr(\"active\")}" }
                        }
                    }
                    FieldError { message: error.read().clone() }
                    div { class: "form-actions",
                        Link { to: Route::Products {}, class: "btn btn-ghost", "{tr(\"cancel\")}" }
                        button {
                            class: "btn btn-primary btn-lg",
                            r#type: "button",
                            disabled: *busy.read(),
                            onclick: move |_| save(),
                            if *busy.read() {
                                "{tr(\"loading\")}"
                            } else {
                                "{tr(\"save\")}"
                            }
                        }
                    }
                }

                section { class: "card image-card",
                    h2 { "{tr(\"image\")}" }
                    div { class: "image-drop",
                        if let Some(preview) = preview {
                            img { src: "{preview}", alt: "{tr(\"image\")}" }
                        } else {
                            div { class: "image-placeholder",
                                img {
                                    src: LOGO,
                                    alt: "{tr(\"image\")}",
                                    class: "product-placeholder-logo large",
                                }
                                span { class: "muted small", "{tr(\"no_image\")}" }
                            }
                        }
                    }
                    button {
                        class: "btn btn-secondary btn-block",
                        r#type: "button",
                        onclick: select_image,
                        "{tr(\"upload_image\")}"
                    }
                    p { class: "muted small", "{tr(\"image_hint\")}" }
                    if let Some(product) = existing.as_ref() {
                        div { class: "image-meta",
                            div { class: "summary-row",
                                span { "{tr(\"stock\")}" }
                                strong { dir: "ltr", "{product.stock_qty}" }
                            }
                            div { class: "summary-row",
                                span { "{tr(\"price\")}" }
                                strong { dir: "ltr",
                                    "{crate::domain::money::format_minor(product.price_minor)} {symbol}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // AUD-02: cost parsing accepts zero; discount parsing stays strict (> 0).
    #[test]
    fn cost_accepts_zero_and_empty_but_discount_requires_positive() {
        // Cost: "" -> None, "0" -> Some(0), "12" -> Some(1200); decimals are rejected.
        assert_eq!(parse_optional_non_negative_amount(""), Ok(None));
        assert_eq!(parse_optional_non_negative_amount("  "), Ok(None));
        assert_eq!(parse_optional_non_negative_amount("0"), Ok(Some(0)));
        assert_eq!(
            parse_optional_non_negative_amount("0.00"),
            Err("error.invalid_amount".to_string())
        );
        assert_eq!(parse_optional_non_negative_amount("12"), Ok(Some(1200)));
        assert_eq!(
            parse_optional_non_negative_amount("-1"),
            Err("error.invalid_amount".to_string())
        );
        assert_eq!(
            parse_optional_non_negative_amount("abc"),
            Err("error.invalid_amount".to_string())
        );

        // Discount: "" -> None, but zero/negative are rejected.
        assert_eq!(parse_optional_amount(""), Ok(None));
        assert_eq!(parse_optional_amount("12"), Ok(Some(1200)));
        assert_eq!(
            parse_optional_amount("0"),
            Err("error.discount_invalid".to_string())
        );
        assert_eq!(
            parse_optional_amount("0.00"),
            Err("error.invalid_amount".to_string())
        );
        assert_eq!(
            parse_optional_amount("-1"),
            Err("error.invalid_amount".to_string())
        );
        assert_eq!(
            parse_optional_amount("abc"),
            Err("error.invalid_amount".to_string())
        );
    }
}
