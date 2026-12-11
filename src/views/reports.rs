use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{
    Badge, EmptyState, FieldError, PageHeader, SectionCard, Spinner, StatCard,
};
use crate::data::products::ProductFilter;
use crate::data::returns::ReturnFilter;
use crate::domain::returns::Return;
use crate::domain::sale::{Sale, SaleStatus};
use crate::domain::shift::ShiftSummary;
use crate::i18n::sale_status_key as status_key;
use crate::platform::clock::format_datetime;
use crate::services::{catalog, reports, services};

#[derive(Clone, PartialEq)]
struct ReportData {
    sales: Vec<Sale>,
    returns: Vec<Return>,
    shifts: Vec<ShiftSummary>,
    profit_minor: i64,
    gross_minor: i64,
    refunds_minor: i64,
    /// Net of refunds for sales made in the range (sale-date cohort).
    net_minor: i64,
}

fn status_tone(status: SaleStatus) -> &'static str {
    match status {
        SaleStatus::Completed => "neutral",
        SaleStatus::PartiallyRefunded => "warning",
        SaleStatus::FullyRefunded => "danger",
    }
}

fn today_input() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Returns `true` only when a file was actually written; a canceled dialog is
/// `Ok(false)` so callers don't report a false success.
fn export_dialog(file_name: &str, contents: &str) -> Result<bool, String> {
    let path = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_file_name(file_name)
        .save_file();
    let Some(mut path) = path else {
        return Ok(false);
    };
    if path.extension().is_none() {
        path.set_extension("csv");
    }
    reports::write_export(&path, contents).map_err(|error| error.key)?;
    Ok(true)
}

#[component]
pub fn ReportsPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let is_admin = state.is_admin();
    let symbol = state.settings.read().currency_symbol.clone();

    let mut from_input = use_signal(today_input);
    let mut to_input = use_signal(today_input);
    let mut cashier_filter = use_signal(|| Option::<i64>::None);
    let mut applied = use_signal(|| (today_input(), today_input(), Option::<i64>::None));
    let mut error = use_signal(|| Option::<String>::None);

    let users = state
        .actor()
        .and_then(|actor| reports::users_for_filter(&actor, &services().db).ok())
        .unwrap_or_default();

    let data = use_resource(move || {
        let applied = applied.read().clone();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(
                move || -> Result<ReportData, crate::domain::errors::AppError> {
                    let Some(actor) = actor else {
                        return Ok(ReportData {
                            sales: Vec::new(),
                            returns: Vec::new(),
                            shifts: Vec::new(),
                            profit_minor: 0,
                            gross_minor: 0,
                            refunds_minor: 0,
                            net_minor: 0,
                        });
                    };
                    let from = crate::platform::clock::parse_date_start(&applied.0)?;
                    let to = crate::platform::clock::parse_date_end(&applied.1)?;
                    let sales = reports::sales_report(
                        &actor,
                        &db,
                        reports::SalesReportFilter {
                            from: Some(from),
                            to: Some(to),
                            cashier_id: applied.2,
                            shift_id: None,
                            payment: None,
                            status: None,
                            query: None,
                            limit: 0,
                        },
                    )?;
                    let returns = reports::returns_report(
                        &actor,
                        &db,
                        ReturnFilter {
                            from: Some(from),
                            to: Some(to),
                            shift_id: None,
                            cashier_id: applied.2,
                            product_id: None,
                            limit: 0,
                        },
                    )?;
                    let shifts = reports::shift_summaries(&actor, &db, applied.2, from, to, 0)?;
                    // Summary cards use SQL/i128-checked totals (not sums over
                    // truncated `Vec`s), and honor the user filter (AUD-03).
                    let cashier_id = applied.2;
                    let profit_minor = reports::profit(&actor, &db, from, to, cashier_id)?;
                    let (gross_minor, refunds_minor, net_minor) = {
                        let conn = db.lock()?;
                        let gross_minor =
                            crate::data::sales::range_totals(&conn, from, to, cashier_id)?.1;
                        // Refunds are listed by refund date; net revenue must be
                        // the sale-date cohort so the cards do not mix cohorts.
                        let refunds_minor =
                            crate::data::returns::range_total(&conn, from, to, cashier_id)?.1;
                        let net_minor =
                            crate::data::sales::net_totals(&conn, from, to, cashier_id)?.0;
                        (gross_minor, refunds_minor, net_minor)
                    };
                    Ok(ReportData {
                        sales,
                        returns,
                        shifts,
                        profit_minor,
                        gross_minor,
                        refunds_minor,
                        net_minor,
                    })
                },
            )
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
        if from_input.read().trim().is_empty() || to_input.read().trim().is_empty() {
            error.set(Some(tr("error.invalid_date").to_string()));
            return;
        }
        error.set(None);
        applied.set((
            from_input.read().clone(),
            to_input.read().clone(),
            *cashier_filter.read(),
        ));
    };

    let mut today = move || {
        let value = today_input();
        from_input.set(value.clone());
        to_input.set(value);
        error.set(None);
        applied.set((today_input(), today_input(), *cashier_filter.read()));
    };

    let current = data();
    let mut export_error = move |failure: String| error.set(Some(tr(&failure).to_string()));

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("reports").to_string(),
                subtitle: Some(tr("date_range").to_string()),
                actions: rsx! {
                    button { class: "btn btn-secondary", r#type: "button", onclick: move |_| today(), "{tr(\"today\")}" }
                },
            }

            section { class: "card filter-bar",
                div { class: "filter-grid",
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
                    if is_admin {
                        label { class: "field",
                            span { "{tr(\"user\")}" }
                            select {
                                value: cashier_filter.read().as_ref().map(|id| id.to_string()).unwrap_or_default(),
                                onchange: move |event| cashier_filter.set(event.value().parse::<i64>().ok()),
                                option { value: "", "{tr(\"all_users\")}" }
                                for user in users.iter() {
                                    option { key: "{user.id}", value: "{user.id}", "{user.display_name}" }
                                }
                            }
                        }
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

            match current {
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
                Some(Ok(bundle)) => rsx! {
                    div { class: "stat-grid",
                        StatCard {
                            label: tr("gross_revenue").to_string(),
                            value: crate::domain::money::format_minor(bundle.gross_minor),
                            hint: Some(symbol.clone()),
                            tone: Some("tone-green".to_string()),
                            icon: Some("trending-up".to_string()),
                        }
                        StatCard {
                            label: tr("returns_total").to_string(),
                            value: crate::domain::money::format_minor(bundle.refunds_minor),
                            hint: Some(format!("{} · {}", symbol, tr("by_refund_date"))),
                            tone: Some("tone-red".to_string()),
                            icon: Some("trending-down".to_string()),
                        }
                        StatCard {
                            label: tr("net_revenue").to_string(),
                            value: crate::domain::money::format_minor(bundle.net_minor),
                            hint: Some(format!("{} · {}", symbol, tr("by_sale_date"))),
                            tone: Some("tone-blue".to_string()),
                            icon: Some("wallet".to_string()),
                        }
                        StatCard {
                            label: tr("profit").to_string(),
                            value: crate::domain::money::format_minor(bundle.profit_minor),
                            hint: Some(tr("cost_of_goods").to_string()),
                            tone: Some("tone-amber".to_string()),
                            icon: Some("coins".to_string()),
                        }
                    }

                    SectionCard {
                        title: tr("sales_report").to_string(),
                        subtitle: Some(format!("{} {}", bundle.sales.len(), tr("results_count"))),
                        actions: rsx! {
                            button {
                                class: "btn btn-secondary btn-sm",
                                r#type: "button",
                                onclick: {
                                    let contents = reports::sales_csv(&bundle.sales);
                                    move |_| {
                                        match export_dialog("sales-report.csv", &contents) {
                                            Ok(true) => state.ok("export_saved"),
                                            Ok(false) => {}
                                            Err(failure) => export_error(failure),
                                        }
                                    }
                                },
                                "{tr(\"export_csv\")}"
                            }
                        },
                        if bundle.sales.is_empty() {
                            EmptyState {
                                title: tr("no_sales").to_string(),
                                icon: Some("receipt".to_string()),
                            }
                        } else {
                            div { class: "table-wrap",
                                table { class: "data-table compact",
                                    thead {
                                        tr {
                                            th { "{tr(\"receipt_no\")}" }
                                            th { "{tr(\"date_time\")}" }
                                            th { "{tr(\"user\")}" }
                                            th { "{tr(\"payment_method\")}" }
                                            th { "{tr(\"total\")}" }
                                            th { "{tr(\"status\")}" }
                                        }
                                    }
                                    tbody {
                                        for sale in bundle.sales.iter() {
                                            tr { key: "{sale.id}",
                                                td { dir: "ltr", "{sale.receipt_no}" }
                                                td { dir: "ltr", "{format_datetime(sale.created_at)}" }
                                                td { "{sale.cashier_name}" }
                                                td { "{tr(sale.payment_method.label_key())}" }
                                                td { dir: "ltr", "{crate::domain::money::format_minor(sale.total_minor)}" }
                                                td {
                                                    Badge {
                                                        label: tr(status_key(sale.status)).to_string(),
                                                        tone: Some(status_tone(sale.status).to_string()),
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
                        title: tr("returns_report").to_string(),
                        subtitle: Some(format!("{} {}", bundle.returns.len(), tr("results_count"))),
                        actions: rsx! {
                            button {
                                class: "btn btn-secondary btn-sm",
                                r#type: "button",
                                onclick: {
                                    let contents = reports::returns_csv(&bundle.returns);
                                    move |_| {
                                        match export_dialog("returns-report.csv", &contents) {
                                            Ok(true) => state.ok("export_saved"),
                                            Ok(false) => {}
                                            Err(failure) => export_error(failure),
                                        }
                                    }
                                },
                                "{tr(\"export_csv\")}"
                            }
                        },
                        if bundle.returns.is_empty() {
                            EmptyState {
                                title: tr("no_returns").to_string(),
                                icon: Some("rotate-ccw".to_string()),
                            }
                        } else {
                            div { class: "table-wrap",
                                table { class: "data-table compact",
                                    thead {
                                        tr {
                                            th { "{tr(\"receipt_no\")}" }
                                            th { "{tr(\"original_receipt\")}" }
                                            th { "{tr(\"date_time\")}" }
                                            th { "{tr(\"user\")}" }
                                            th { "{tr(\"refund_total\")}" }
                                        }
                                    }
                                    tbody {
                                        for ret in bundle.returns.iter() {
                                            tr { key: "{ret.id}",
                                                td { dir: "ltr", "{ret.return_no}" }
                                                td { dir: "ltr", "{ret.sale_receipt_no}" }
                                                td { dir: "ltr", "{format_datetime(ret.created_at)}" }
                                                td { "{ret.processed_by_name}" }
                                                td { dir: "ltr", "{crate::domain::money::format_minor(ret.total_minor)}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    SectionCard {
                        title: tr("shift_history").to_string(),
                        subtitle: Some(tr("shift_period").to_string()),
                        actions: rsx! {
                            button {
                                class: "btn btn-secondary btn-sm",
                                r#type: "button",
                                onclick: {
                                    let contents = reports::shifts_csv(&bundle.shifts);
                                    move |_| {
                                        match export_dialog("shifts-report.csv", &contents) {
                                            Ok(true) => state.ok("export_saved"),
                                            Ok(false) => {}
                                            Err(failure) => export_error(failure),
                                        }
                                    }
                                },
                                "{tr(\"export_csv\")}"
                            }
                        },
                        if bundle.shifts.is_empty() {
                            EmptyState { title: tr("no_data").to_string(), icon: Some("clock".to_string()) }
                        } else {
                            div { class: "table-wrap",
                                table { class: "data-table compact",
                                    thead {
                                        tr {
                                            th { "{tr(\"user\")}" }
                                            th { "{tr(\"started\")}" }
                                            th { "{tr(\"ended\")}" }
                                            th { "{tr(\"sales_count\")}" }
                                            th { "{tr(\"sales_total\")}" }
                                            th { "{tr(\"refunds\")}" }
                                            th { "{tr(\"variance\")}" }
                                        }
                                    }
                                    tbody {
                                        for shift in bundle.shifts.iter() {
                                            tr { key: "{shift.shift.id}",
                                                td { "{shift.shift.user_name}" }
                                                td { dir: "ltr", "{format_datetime(shift.shift.started_at)}" }
                                                td {
                                                    if let Some(ended) = shift.shift.ended_at {
                                                        span { dir: "ltr", "{format_datetime(ended)}" }
                                                    } else {
                                                        span { class: "muted", "{tr(\"shift_open\")}" }
                                                    }
                                                }
                                                td { dir: "ltr", "{shift.sales_count}" }
                                                td { dir: "ltr",
                                                    "{crate::domain::money::format_minor(shift.sales_gross_minor)}"
                                                }
                                                td { dir: "ltr",
                                                    "{crate::domain::money::format_minor(shift.refunds_total_minor)}"
                                                }
                                                td { dir: "ltr",
                                                    "{shift.variance_minor.map(crate::domain::money::format_minor).unwrap_or_else(|| \"—\".to_string())}"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    SectionCard {
                        title: tr("inventory_report").to_string(),
                        subtitle: Some(tr("inventory_value_retail").to_string()),
                        actions: rsx! {
                            button {
                                class: "btn btn-secondary btn-sm",
                                r#type: "button",
                                onclick: move |_| {
                                    let Some(actor) = state.actor() else {
                                        return;
                                    };
                                    let result = catalog::list_products(
                                        &actor,
                                        &services().db,
                                        &ProductFilter {
                                            query: String::new(),
                                            category_id: None,
                                            only_active: false,
                                            low_stock: false,
                                            limit: 0,
                                            offset: 0,
                                        },
                                    );
                                    match result {
                                        Ok(items) => {
                                            let contents = reports::inventory_csv(&items);
                                            match export_dialog("inventory-report.csv", &contents) {
                                                Ok(true) => state.ok("export_saved"),
                                                Ok(false) => {}
                                                Err(failure) => export_error(failure),
                                            }
                                        }
                                        Err(failure) => error.set(Some(tr(&failure.key).to_string())),
                                    }
                                },
                                "{tr(\"export_csv\")}"
                            }
                        },
                        p { class: "muted small", "{tr(\"inventory_report\")}" }
                    }
                },
            }
        }
    }
}
