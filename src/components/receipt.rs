use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{Modal, MoneyText};
use crate::domain::money::format_minor;
use crate::domain::returns::ReturnDetail;
use crate::domain::sale::{PaymentMethod, SaleDetail};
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
        div { class, dir: "{dir}", lang: lang.code(), style: "width: {settings.receipt_width_mm}mm;", "data-testid": "receipt-view",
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
fn SaleReceipt(detail: SaleDetail, settings: crate::domain::settings::Settings) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let t = move |key: &str| crate::i18n::t(lang, key);
    let sale = &detail.sale;
    rsx! {
        div { class: "receipt-meta",
            div { span { "{t(\"receipt_no\")}" } strong { dir: "ltr", "{sale.receipt_no}" } }
            div { span { "{t(\"date_time\")}" } strong { dir: "ltr", "{format_datetime(sale.created_at)}" } }
            div { span { "{t(\"cashier\")}" } strong { "{sale.cashier_name}" } }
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
            div { span { "{t(\"subtotal\")}" } MoneyText { minor: sale.subtotal_minor, symbol: settings.currency_symbol.clone() } }
            if sale.discount_total_minor > 0 {
                div { span { "{t(\"discount\")}" } MoneyText { minor: -sale.discount_total_minor, symbol: settings.currency_symbol.clone() } }
            }
            if sale.tax_total_minor > 0 {
                div { span { "{t(\"tax\")}" } MoneyText { minor: sale.tax_total_minor, symbol: settings.currency_symbol.clone() } }
            }
            div { class: "receipt-grand", span { "{t(\"total\")}" } MoneyText { minor: sale.total_minor, symbol: settings.currency_symbol.clone() } }
        }
        div { class: "receipt-payment",
            div {
                span { "{t(\"payment_method\")}" }
                strong { if sale.payment_method == PaymentMethod::Cash { "{t(\"cash\")}" } else { "{t(\"card\")}" } }
            }
            if let Some(received) = sale.cash_received_minor {
                div { span { "{t(\"cash_received\")}" } strong { dir: "ltr", "{format_minor(received)}" } }
            }
            if let Some(change) = sale.change_minor {
                div { span { "{t(\"change\")}" } strong { dir: "ltr", "{format_minor(change)}" } }
            }
        }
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
            div { span { "{t(\"receipt_no\")}" } strong { dir: "ltr", "{ret.return_no}" } }
            div { span { "{t(\"original_receipt\")}" } strong { dir: "ltr", "{ret.sale_receipt_no}" } }
            div { span { "{t(\"date_time\")}" } strong { dir: "ltr", "{format_datetime(ret.created_at)}" } }
            div { span { "{t(\"cashier\")}" } strong { "{ret.processed_by_name}" } }
            if let Some(approved) = &ret.approved_by_name {
                div { span { "{t(\"manager_approval\")}" } strong { "{approved}" } }
            }
        }
        table { class: "receipt-table",
            thead {
                tr {
                    th { "{t(\"items\")}" }
                    th { "{t(\"quantity\")}" }
                    th { "{t(\"refund_amount\")}" }
                }
            }
            tbody {
                for item in detail.items.iter() {
                    tr {
                        td { "{item.product_name}" }
                        td { dir: "ltr", "{item.quantity}" }
                        td { dir: "ltr", "{format_minor(item.refund_amount_minor)}" }
                    }
                }
            }
        }
        div { class: "receipt-totals",
            div { class: "receipt-grand", span { "{t(\"refund_total\")}" } MoneyText { minor: ret.total_minor, symbol: settings.currency_symbol.clone() } }
        }
        div { class: "receipt-payment",
            div {
                span { "{t(\"payment_method\")}" }
                strong { if ret.payment_method == PaymentMethod::Cash { "{t(\"cash\")}" } else { "{t(\"card\")}" } }
            }
            div { span { "{t(\"return_reason\")}" } strong { "{ret.reason}" } }
            if let Some(note) = &ret.note {
                div { span { "{t(\"note\")}" } strong { "{note}" } }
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
