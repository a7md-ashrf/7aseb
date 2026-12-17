use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{Modal, MoneyText};
use crate::domain::money::format_minor;
use crate::domain::returns::ReturnDetail;
use crate::domain::sale::SaleDetail;
use crate::platform::clock::format_datetime;

#[derive(Debug, Clone, PartialEq)]
pub enum ReceiptData {
    Sale(SaleDetail),
    Refund(ReturnDetail),
}

#[component]
pub fn ReceiptView(data: ReceiptData, #[props(default)] print_area: bool) -> Element {
    let state = use_context::<AppState>();
    let settings = state.settings.read().clone();
    let lang = state.lang();
    let dir = lang.direction();
    let t = move |key: &str| crate::i18n::t(lang, key);
    let class = if print_area {
        "receipt receipt-print-area"
    } else {
        "receipt"
    };
    let policy_window_days = match &data {
        ReceiptData::Sale(detail) => detail.sale.return_window_days,
        ReceiptData::Refund(_) => settings.return_window_days,
    };
    rsx! {
        div {
            class,
            dir: "{dir}",
            lang: lang.code(),
            style: "width: {settings.receipt_width_mm}mm;",
            "data-testid": "receipt-view",
            div { class: "receipt-store",
                if !settings.store_name.trim().is_empty() {
                    h2 { "{settings.store_name}" }
                }
                if !settings.store_address.trim().is_empty() {
                    p { "{settings.store_address}" }
                }
                div { class: "receipt-store-meta",
                    if !settings.store_phone.trim().is_empty() {
                        span { "{settings.store_phone}" }
                    }
                    if !settings.tax_number.trim().is_empty() {
                        span { "{t(\"tax_number\")}: {settings.tax_number}" }
                    }
                }
                if !settings.receipt_header.trim().is_empty() {
                    p { class: "receipt-header-text", "{settings.receipt_header}" }
                }
            }
            match data {
                ReceiptData::Sale(detail) => rsx! {
                    SaleReceipt { detail, settings: settings.clone() }
                },
                ReceiptData::Refund(detail) => rsx! {
                    RefundReceipt { detail, settings: settings.clone() }
                },
            }
            div { class: "receipt-policy",
                p { "{settings.return_policy_for(policy_window_days, lang)}" }
            }
            if !settings.receipt_footer.trim().is_empty() {
                p { class: "receipt-footer", "{settings.receipt_footer}" }
            }
            p { class: "receipt-thanks", "{t(\"thank_you\")}" }
        }
    }
}

#[component]
pub fn ReceiptWatermark() -> Element {
    rsx! {
        div { class: "receipt-watermark",
            a {
                href: crate::components::ui::GITHUB_PROFILE_URL,
                target: "_blank",
                rel: "noopener noreferrer",
                dir: "ltr",
                {crate::components::ui::GITHUB_PROFILE_LABEL}
            }
        }
    }
}

#[component]
fn SaleReceipt(detail: SaleDetail, settings: crate::domain::settings::Settings) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let t = move |key: &str| crate::i18n::t(lang, key);
    let sale = &detail.sale;
    rsx! {
        div { class: "receipt-meta",
            div {
                span { "{t(\"receipt_no\")}" }
                strong { dir: "ltr", "{sale.receipt_no}" }
            }
            div {
                span { "{t(\"date_time\")}" }
                strong { dir: "ltr", "{format_datetime(sale.created_at)}" }
            }
            div {
                span { "{t(\"user\")}" }
                strong { "{sale.cashier_name}" }
            }
        }
        table { class: "receipt-table",
            thead {
                tr {
                    th { "{t(\"items\")}" }
                    th { "{t(\"quantity\")}" }
                    th { "{t(\"price\")}" }
                    th { "{t(\"total\")}" }
                }
            }
            tbody {
                for item in detail.items.iter() {
                    tr {
                        td { "{item.name_snapshot}" }
                        td { dir: "ltr", "{item.quantity}" }
                        td { dir: "ltr", "{format_minor(item.unit_price_minor)}" }
                        td { dir: "ltr", "{format_minor(item.final_amount_minor)}" }
                    }
                }
            }
        }
        div { class: "receipt-totals",
            div {
                span { "{t(\"subtotal\")}" }
                MoneyText {
                    minor: sale.gross_subtotal_minor(),
                    symbol: settings.currency_symbol.clone(),
                }
            }
            if sale.discount_total_minor > 0 {
                div {
                    span { "{t(\"discount\")}" }
                    MoneyText {
                        minor: -sale.discount_total_minor,
                        symbol: settings.currency_symbol.clone(),
                    }
                }
            }
            if sale.offer_discount_minor > 0 {
                div {
                    span { "{t(\"offer_discount\")}" }
                    MoneyText {
                        minor: -sale.offer_discount_minor,
                        symbol: settings.currency_symbol.clone(),
                    }
                }
            }
            if sale.tax_total_minor > 0 {
                div {
                    span {
                        "{t(\"tax\")}"
                        if sale.tax_inclusive {
                            " ({t(\"tax_included\")})"
                        }
                    }
                    MoneyText {
                        minor: sale.tax_total_minor,
                        symbol: settings.currency_symbol.clone(),
                    }
                }
            }
            div { class: "receipt-grand",
                span { "{t(\"total\")}" }
                MoneyText {
                    minor: sale.total_minor,
                    symbol: settings.currency_symbol.clone(),
                }
            }
        }
        div { class: "receipt-payment",
            div {
                span { "{t(\"payment_method\")}" }
                strong { "{t(sale.payment_method.label_key())}" }
            }
            if let Some(received) = sale.cash_received_minor {
                div {
                    span { "{t(\"cash_received\")}" }
                    strong { dir: "ltr", "{format_minor(received)}" }
                }
            }
            if let Some(change) = sale.change_minor {
                div {
                    span { "{t(\"change\")}" }
                    strong { dir: "ltr", "{format_minor(change)}" }
                }
            }
            if let Some(debt) = &detail.debt {
                div {
                    span { "{t(\"customer\")}" }
                    strong { "{debt.customer_name}" }
                }
                div {
                    span { "{t(\"deposit\")}" }
                    strong { dir: "ltr", "{format_minor(debt.initial_payment_minor)}" }
                }
                div {
                    span { "{t(\"initial_outstanding\")}" }
                    strong { dir: "ltr", "{format_minor(debt.initial_outstanding_minor)}" }
                }
            }
        }
        ReceiptWatermark {}
    }
}

#[component]
fn RefundReceipt(detail: ReturnDetail, settings: crate::domain::settings::Settings) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let t = move |key: &str| crate::i18n::t(lang, key);
    let ret = &detail.ret;
    rsx! {
        div { class: "receipt-kind", "{t(\"refund_receipt\")}" }
        div { class: "receipt-meta",
            div {
                span { "{t(\"receipt_no\")}" }
                strong { dir: "ltr", "{ret.return_no}" }
            }
            div {
                span { "{t(\"original_receipt\")}" }
                strong { dir: "ltr", "{ret.sale_receipt_no}" }
            }
            div {
                span { "{t(\"date_time\")}" }
                strong { dir: "ltr", "{format_datetime(ret.created_at)}" }
            }
            div {
                span { "{t(\"user\")}" }
                strong { "{ret.processed_by_name}" }
            }
        }
        table { class: "receipt-table",
            thead {
                tr {
                    th { "{t(\"items\")}" }
                    th { "{t(\"quantity\")}" }
                    th { "{t(\"refund_amount\")}" }
                    th { "{t(\"disposition\")}" }
                }
            }
            tbody {
                for item in detail.items.iter() {
                    tr {
                        td { "{item.product_name}" }
                        td { dir: "ltr", "{item.quantity}" }
                        td { dir: "ltr", "{format_minor(item.refund_amount_minor)}" }
                        td {
                            match item.disposition {
                                crate::domain::returns::ReturnDisposition::Sellable => "{t(\"return_sellable\")}",
                                crate::domain::returns::ReturnDisposition::Damaged => "{t(\"return_damaged\")}",
                                crate::domain::returns::ReturnDisposition::WriteOff => {
                                    "{t(\"return_write_off\")}"
                                }
                            }
                        }
                    }
                }
            }
        }
        div { class: "receipt-totals",
            div { class: "receipt-grand",
                span { "{t(\"refund_total\")}" }
                MoneyText {
                    minor: ret.total_minor,
                    symbol: settings.currency_symbol.clone(),
                }
            }
            for settlement in detail.settlements.iter() {
                div { key: "{settlement.id}",
                    span {
                        match settlement.kind {
                            crate::domain::returns::ReturnSettlementKind::DebtReduction => {
                                "{t(\"debt_reduction\")}"
                            }
                            crate::domain::returns::ReturnSettlementKind::Cash => "{t(\"cash\")}",
                            crate::domain::returns::ReturnSettlementKind::Card => "{t(\"card\")}",
                        }
                    }
                    strong { dir: "ltr", "{format_minor(settlement.amount_minor)}" }
                }
            }
        }
        div { class: "receipt-payment",
            div {
                span { "{t(\"payment_method\")}" }
                strong { "{t(ret.payment_method.label_key())}" }
            }
            div {
                span { "{t(\"return_reason\")}" }
                strong { "{ret.reason}" }
            }
            if let Some(note) = &ret.note {
                div {
                    span { "{t(\"note\")}" }
                    strong { "{note}" }
                }
            }
        }
        ReceiptWatermark {}
    }
}

#[component]
pub fn PurchaseReceiptModal(
    data: crate::domain::treasury::PurchaseReceipt,
    on_close: EventHandler<()>,
) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let t = move |key: &str| crate::i18n::t(lang, key);
    let settings = state.settings.read().clone();
    rsx! {
        Modal {
            title: t("restock_receipt").to_string(),
            wide: true,
            on_close,
            footer: rsx! {
                button {
                    class: "btn btn-secondary",
                    r#type: "button",
                    onclick: move |_| on_close.call(()),
                    "{t(\"close\")}"
                }
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    onclick: move |_| crate::platform::print::print(),
                    "{t(\"print_receipt\")}"
                }
            },
            div {
                class: "receipt-print-area",
                style: "width: {settings.receipt_width_mm}mm",
                div { class: "receipt-store",
                    h2 { "{settings.store_name}" }
                    p { "{t(\"restock_receipt\")}" }
                }
                div { class: "receipt-meta",
                    div { span { "{t(\"receipt_no\")}" } strong { dir: "ltr", "#{data.id}" } }
                    div { span { "{t(\"date_time\")}" } strong { dir: "ltr", "{format_datetime(data.created_at)}" } }
                    if let Some(supplier) = &data.supplier_reference {
                        div { span { "{t(\"supplier\")}" } strong { "{supplier}" } }
                    }
                }
                table { class: "receipt-table",
                    thead {
                        tr {
                            th { "{t(\"product_name\")}" }
                            th { "{t(\"quantity\")}" }
                            th { "{t(\"unit_cost\")}" }
                            th { "{t(\"total\")}" }
                        }
                    }
                    tbody {
                        for line in data.lines.iter() {
                            tr {
                                td {
                                    "{line.product_name}"
                                    div { class: "muted small", dir: "ltr", "{line.product_sku}" }
                                }
                                td { dir: "ltr", "{line.quantity}" }
                                td { dir: "ltr", "{format_minor(line.unit_cost_minor)}" }
                                td { dir: "ltr", "{format_minor(line.total_cost_minor)}" }
                            }
                        }
                    }
                }
                div { class: "receipt-totals",
                    div { class: "receipt-grand", span { "{t(\"total\")}" } MoneyText { minor: data.total_cost_minor, symbol: settings.currency_symbol.clone() } }
                }
                div { class: "receipt-payment",
                    for payment in data.payments.iter() {
                        div {
                            span {
                                if payment.source_kind == crate::domain::treasury::PurchaseSourceKind::PosCash {
                                    "{t(\"pos_source\")}"
                                } else {
                                    "{t(\"external_source\")}"
                                }
                            }
                            strong { dir: "ltr", "{format_minor(payment.amount_minor)}" }
                        }
                    }
                    if let Some(note) = &data.note {
                        div { span { "{t(\"note\")}" } strong { "{note}" } }
                    }
                }
                ReceiptWatermark {}
            }
        }
    }
}

#[component]
pub fn ReceiptModal(data: ReceiptData, on_close: EventHandler<()>) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let t = move |key: &str| crate::i18n::t(lang, key);
    rsx! {
        Modal {
            title: t("receipt_preview").to_string(),
            wide: true,
            on_close,
            footer: rsx! {
                button {
                    class: "btn btn-secondary",
                    r#type: "button",
                    onclick: move |_| on_close.call(()),
                    "{t(\"close\")}"
                }
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    onclick: move |_| {
                        crate::platform::print::print();
                    },
                    "{t(\"print_receipt\")}"
                }
            },
            ReceiptView { data: data.clone(), print_area: true }
        }
    }
}
