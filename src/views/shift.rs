use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{
    Badge, EmptyState, FieldError, Icon, MoneyText, PageHeader, SectionCard, Spinner, StatCard,
};
use crate::domain::shift::ShiftSummary;
use crate::i18n::Language;
use crate::platform::clock::format_datetime;
use crate::routes::Route;
use crate::services::{services, shifts};

fn duration_label(started_at: i64, ended_at: Option<i64>, language: Language) -> String {
    let end = ended_at.unwrap_or_else(crate::platform::clock::now_ms);
    let minutes = ((end - started_at).max(0) / 60_000).max(0);
    let hours = minutes / 60;
    let rest = minutes % 60;
    match (language, hours > 0) {
        (Language::Ar, true) => format!("{hours}س {rest}د"),
        (Language::Ar, false) => format!("{rest}د"),
        (Language::En, true) => format!("{hours}h {rest}m"),
        (Language::En, false) => format!("{rest}m"),
    }
}

#[component]
pub fn ShiftPage() -> Element {
    let mut state = use_context::<AppState>();
    let navigator = use_navigator();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let symbol = state.settings.read().currency_symbol.clone();
    let cash_drawer = state.settings.read().cash_drawer_enabled;

    let mut summary = use_resource(move || async move {
        let db = services().db.clone();
        let actor = state.actor();
        tokio::task::spawn_blocking(move || match actor {
            Some(actor) => shifts::current_summary(&db, &actor),
            None => Ok(None),
        })
        .await
        .unwrap_or_else(|error| {
            Err(crate::domain::errors::err_detail(
                "error.database",
                error.to_string(),
            ))
        })
    });

    let mut history = use_resource(move || async move {
        let db = services().db.clone();
        let actor = state.actor();
        tokio::task::spawn_blocking(move || match actor {
            Some(actor) => shifts::summaries(&db, &actor, None, i64::MIN, i64::MAX, 20),
            None => Ok(Vec::new()),
        })
        .await
        .unwrap_or_else(|error| {
            Err(crate::domain::errors::err_detail(
                "error.database",
                error.to_string(),
            ))
        })
    });

    let mut counted = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);
    let mut show_close = use_signal(|| false);
    let mut busy = use_signal(|| false);

    let current = summary();
    let expected = current
        .as_ref()
        .and_then(|result| result.as_ref().ok())
        .and_then(|summary| summary.as_ref())
        .map(|summary| summary.expected_cash_minor)
        .unwrap_or(0);
    let counted_value =
        crate::domain::money::parse_amount(&counted.read()).map(|amount| amount.minor());
    let variance = counted_value.map(|counted| counted.saturating_sub(expected));

    let mut open_close = move || {
        counted.set(crate::domain::money::format_minor(expected));
        note.set(String::new());
        error.set(None);
        show_close.set(true);
    };

    let mut confirm_close = move || {
        if *busy.read() {
            return;
        }
        let Some(actor) = state.actor() else {
            error.set(Some(tr("login_required").to_string()));
            return;
        };
        let counted_minor = if cash_drawer {
            match crate::domain::money::parse_amount(&counted.read()) {
                Some(amount) => Some(amount.minor()),
                None => {
                    error.set(Some(tr("error.invalid_amount").to_string()));
                    return;
                }
            }
        } else {
            None
        };
        busy.set(true);
        let note_value = note.read().trim().to_string();
        let result = shifts::close_current(
            &services().db,
            &actor,
            counted_minor,
            if note_value.is_empty() {
                None
            } else {
                Some(note_value.as_str())
            },
        );
        busy.set(false);
        match result {
            Ok(_) => {
                show_close.set(false);
                state.ok("shift_ended");
                // The shift is already closed in the DB; only clear memory
                // state so close_current_shift is not called a second time.
                state.clear_session();
                navigator.push(Route::Login {});
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let mut refresh = move || {
        summary.restart();
        history.restart();
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("nav.shift").to_string(),
                subtitle: Some(tr("shift_summary").to_string()),
                actions: rsx! {
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        onclick: move |_| refresh(),
                        "{tr(\"refresh\")}"
                    }
                },
            }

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
                Some(Ok(None)) => rsx! {
                    EmptyState {
                        title: tr("no_active_shift").to_string(),
                        hint: Some(tr("shift_open_hint").to_string()),
                        icon: Some("clock".to_string()),
                    }
                },
                Some(Ok(Some(summary))) => rsx! {
                    ShiftDetail {
                        summary: summary.clone(),
                        symbol: symbol.clone(),
                        cash_drawer,
                        on_close: move |_| open_close(),
                    }
                },
            }

            SectionCard {
                title: tr("shift_history").to_string(),
                subtitle: Some(tr("shift_period").to_string()),
                match history() {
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
                    Some(Ok(list)) => {
                        if list.is_empty() {
                            rsx! {
                                EmptyState { title: tr("no_data").to_string(), icon: Some("clock".to_string()) }
                            }
                        } else {
                            rsx! {
                                div { class: "table-wrap",
                                    table { class: "data-table",
                                        thead {
                                            tr {
                                                th { "{tr(\"user\")}" }
                                                th { "{tr(\"started\")}" }
                                                th { "{tr(\"ended\")}" }
                                                th { "{tr(\"sales_count\")}" }
                                                th { "{tr(\"sales_total\")}" }
                                                th { "{tr(\"refunds\")}" }
                                                th { "{tr(\"expected_cash\")}" }
                                                th { "{tr(\"counted_cash\")}" }
                                                th { "{tr(\"variance\")}" }
                                                th { "{tr(\"status\")}" }
                                            }
                                        }
                                        tbody {
                                            for item in list.iter() {
                                                ShiftHistoryRow {
                                                    key: "{item.shift.id}",
                                                    summary: item.clone(),
                                                    symbol: symbol.clone(),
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

        if *show_close.read() {
            div {
                class: "modal-backdrop",
                role: "presentation",
                onclick: move |_| show_close.set(false),
                div {
                    class: "modal",
                    role: "dialog",
                    aria_modal: "true",
                    onclick: move |event| event.stop_propagation(),
                    div { class: "modal-head",
                        h2 { "{tr(\"end_shift\")}" }
                        button {
                            class: "icon-btn",
                            r#type: "button",
                            aria_label: "close",
                            onclick: move |_| show_close.set(false),
                            Icon { name: "x", size: 18 }
                        }
                    }
                    div { class: "modal-body",
                        p { class: "muted", "{tr(\"close_shift_confirm\")}" }
                        div { class: "summary-row total",
                            span { "{tr(\"expected_cash\")}" }
                            MoneyText { minor: expected, symbol: symbol.clone() }
                        }
                        if cash_drawer {
                            label { class: "field",
                                span { "{tr(\"counted_cash\")}" }
                                input {
                                    r#type: "text",
                                    inputmode: "numeric",
                                    dir: "ltr",
                                    class: "amount-input",
                                    value: "{counted}",
                                    oninput: move |event| counted.set(event.value()),
                                }
                            }
                            div { class: "summary-row",
                                span { "{tr(\"variance\")}" }
                                if let Some(variance) = variance {
                                    span {
                                        class: if variance == 0 { "variance ok" } else if variance > 0 { "variance over" } else { "variance short" },
                                        dir: "ltr",
                                        "{crate::domain::money::format_minor(variance)}"
                                    }
                                } else {
                                    span { class: "muted", "—" }
                                }
                            }
                        } else {
                            p { class: "muted small", "{tr(\"shift_incomplete\")}" }
                        }
                        label { class: "field",
                            span { "{tr(\"close_note\")} ({tr(\"optional\")})" }
                            textarea {
                                rows: 2,
                                value: "{note}",
                                oninput: move |event| note.set(event.value()),
                            }
                        }
                        FieldError { message: error.read().clone() }
                    }
                    div { class: "modal-footer",
                        button {
                            class: "btn btn-ghost",
                            r#type: "button",
                            onclick: move |_| show_close.set(false),
                            "{tr(\"cancel\")}"
                        }
                        button {
                            class: "btn btn-danger",
                            r#type: "button",
                            disabled: *busy.read(),
                            onclick: move |_| confirm_close(),
                            if *busy.read() {
                                "{tr(\"loading\")}"
                            } else {
                                "{tr(\"end_shift\")}"
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ShiftDetail(
    summary: ShiftSummary,
    symbol: String,
    cash_drawer: bool,
    on_close: EventHandler<()>,
) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let shift = &summary.shift;
    let mut clock = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            clock += 1;
        }
    });
    let _ = clock();
    let duration = duration_label(shift.started_at, None, lang);
    rsx! {
        div { class: "stat-grid",
            StatCard {
                label: tr("opening_cash").to_string(),
                value: crate::domain::money::format_minor(shift.opening_cash_snapshot_minor),
                hint: Some(format!("{} {symbol}", tr("shift_open"))),
                icon: Some("wallet".to_string()),
            }
            StatCard {
                label: tr("cash_sales").to_string(),
                value: crate::domain::money::format_minor(summary.cash_sales_minor),
                tone: Some("tone-green".to_string()),
                icon: Some("banknote".to_string()),
            }
            StatCard {
                label: tr("card_sales").to_string(),
                value: crate::domain::money::format_minor(summary.card_sales_minor),
                tone: Some("tone-blue".to_string()),
                icon: Some("credit-card".to_string()),
            }
            StatCard {
                label: tr("credit_sales").to_string(),
                value: crate::domain::money::format_minor(summary.credit_sales_minor),
                tone: Some("tone-amber".to_string()),
                icon: Some("wallet".to_string()),
            }
            StatCard {
                label: tr("debt_collections").to_string(),
                value: crate::domain::money::format_minor(
                    summary
                        .debt_cash_collections_minor
                        .saturating_add(summary.debt_card_collections_minor),
                ),
                tone: Some("tone-green".to_string()),
                icon: Some("banknote".to_string()),
            }
            StatCard {
                label: tr("debt_reductions").to_string(),
                value: crate::domain::money::format_minor(summary.debt_return_reductions_minor),
                tone: Some("tone-blue".to_string()),
                icon: Some("rotate-ccw".to_string()),
            }
            StatCard {
                label: tr("refunds").to_string(),
                value: crate::domain::money::format_minor(summary.refunds_total_minor),
                hint: Some(format!("{} {}", summary.refunds_count, tr("refunds"))),
                tone: Some("tone-red".to_string()),
                icon: Some("rotate-ccw".to_string()),
            }
        }

        SectionCard {
            title: tr("current_shift").to_string(),
            subtitle: Some(format!("{} · {}", shift.user_name, format_datetime(shift.started_at))),
            actions: rsx! {
                Badge { label: tr("shift_open").to_string(), tone: Some("success".to_string()) }
            },
            div { class: "shift-detail-grid",
                div { class: "detail-list",
                    div { class: "summary-row",
                        span { "{tr(\"user\")}" }
                        strong { "{shift.user_name}" }
                    }
                    div { class: "summary-row",
                        span { "{tr(\"started\")}" }
                        strong { dir: "ltr", "{format_datetime(shift.started_at)}" }
                    }
                    div { class: "summary-row",
                        span { "{tr(\"duration\")}" }
                        strong { dir: "ltr", "{duration}" }
                    }
                    div { class: "summary-row",
                        span { "{tr(\"sales_count\")}" }
                        strong { dir: "ltr", "{summary.sales_count}" }
                    }
                    div { class: "summary-row",
                        span { "{tr(\"sales_total\")}" }
                        strong { dir: "ltr",
                            "{crate::domain::money::format_minor(summary.sales_gross_minor)}"
                        }
                    }
                }
                div { class: "cash-box",
                    span { class: "muted small", "{tr(\"expected_cash\")}" }
                    MoneyText {
                        minor: summary.expected_cash_minor,
                        symbol: symbol.clone(),
                    }
                    p { class: "muted small", "{tr(\"opening_float_hint\")}" }
                    button {
                        class: "btn btn-danger btn-block",
                        r#type: "button",
                        "data-testid": "end-shift-btn",
                        onclick: move |_| on_close.call(()),
                        "{tr(\"end_shift\")}"
                    }
                    if !cash_drawer {
                        p { class: "muted small", "{tr(\"shift_incomplete\")}" }
                    }
                }
            }
        }
    }
}

#[component]
fn ShiftHistoryRow(summary: ShiftSummary, symbol: String) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let shift = &summary.shift;
    let variance = summary.variance_minor;
    rsx! {
        tr {
            td { "{shift.user_name}" }
            td { dir: "ltr", "{format_datetime(shift.started_at)}" }
            td {
                if let Some(ended) = shift.ended_at {
                    span { dir: "ltr", "{format_datetime(ended)}" }
                } else {
                    Badge {
                        label: tr("shift_open").to_string(),
                        tone: Some("success".to_string()),
                    }
                }
            }
            td { dir: "ltr", "{summary.sales_count}" }
            td { dir: "ltr", "{crate::domain::money::format_minor(summary.sales_gross_minor)}" }
            td { dir: "ltr", "{crate::domain::money::format_minor(summary.refunds_total_minor)}" }
            td { dir: "ltr", "{crate::domain::money::format_minor(summary.expected_cash_minor)}" }
            td {
                if let Some(counted) = summary.counted_cash_minor {
                    span { dir: "ltr", "{crate::domain::money::format_minor(counted)}" }
                } else {
                    span { class: "muted", "{tr(\"skip_count\")}" }
                }
            }
            td {
                if let Some(variance) = variance {
                    span {
                        class: if variance == 0 { "variance ok" } else if variance > 0 { "variance over" } else { "variance short" },
                        dir: "ltr",
                        "{crate::domain::money::format_minor(variance)}"
                    }
                } else {
                    span { class: "muted", "—" }
                }
            }
            td {
                if shift.is_open {
                    Badge {
                        label: tr("shift_open").to_string(),
                        tone: Some("success".to_string()),
                    }
                } else {
                    Badge {
                        label: tr("shift_closed").to_string(),
                        tone: Some("neutral".to_string()),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_is_localized() {
        let started = 1_000_000;
        let ended = started + 125 * 60_000;
        assert_eq!(duration_label(started, Some(ended), Language::En), "2h 5m");
        assert_eq!(duration_label(started, Some(ended), Language::Ar), "2س 5د");
        assert_eq!(
            duration_label(started, Some(started + 5 * 60_000), Language::En),
            "5m"
        );
    }
}
