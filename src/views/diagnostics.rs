use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{Badge, EmptyState, PageHeader, SectionCard, Spinner};
use crate::services::{catalog, services, Diagnostics};

#[component]
pub fn DiagnosticsPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let mut tick = use_signal(|| 0u32);
    let mut error = use_signal(|| Option::<String>::None);

    let diagnostics = use_resource(move || {
        let _ = tick();
        async move {
            let services = services().clone();
            tokio::task::spawn_blocking(move || services.diagnostics())
                .await
                .unwrap_or_else(|error| {
                    Err(crate::domain::errors::err_detail(
                        "error.database",
                        error.to_string(),
                    ))
                })
        }
    });

    let mut rebuild = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        match catalog::rebuild_search_index(&actor, &services().db) {
            Ok(_) => {
                state.ok("saved");
                error.set(None);
                tick += 1;
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("diagnostics").to_string(),
                subtitle: Some(tr("schema_version").to_string()),
                actions: rsx! {
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        onclick: move |_| rebuild(),
                        "{tr(\"rebuild_search_index\")}"
                    }
                    button { class: "btn btn-primary", r#type: "button", onclick: move |_| tick += 1, "{tr(\"refresh\")}" }
                },
            }

            if let Some(failure) = error.read().clone() {
                // AUD-11: `error` already stores the translated message; don't translate twice.
                div { class: "callout danger", "{failure}" }
            }

            match diagnostics() {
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
                Some(Ok(data)) => rsx! {
                    DiagnosticCards { data }
                },
            }
        }
    }
}

#[component]
fn DiagnosticCards(data: Diagnostics) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let health_ok = data.integrity == "ok"
        && data.fts_ok
        && data.ledger_mismatches.is_empty()
        && data.invariant_violations.is_empty();
    rsx! {
        div { class: "diag-grid",
            div { class: "card diag-card",
                span { class: "muted small", "{tr(\"app_version\")}" }
                strong { dir: "ltr", "7aseb {data.app_version}" }
            }
            div { class: "card diag-card",
                span { class: "muted small", "{tr(\"schema_version\")}" }
                strong { dir: "ltr", "{data.schema_version}" }
            }
            div { class: "card diag-card",
                span { class: "muted small", "{tr(\"integrity\")}" }
                if data.integrity == "ok" {
                    Badge {
                        label: tr("ok").to_string(),
                        tone: Some("success".to_string()),
                    }
                } else {
                    Badge {
                        label: data.integrity.clone(),
                        tone: Some("danger".to_string()),
                    }
                }
            }
            div { class: "card diag-card",
                span { class: "muted small", "{tr(\"fts\")}" }
                if data.fts_ok {
                    Badge {
                        label: tr("ok").to_string(),
                        tone: Some("success".to_string()),
                    }
                } else {
                    Badge {
                        label: tr("error").to_string(),
                        tone: Some("danger".to_string()),
                    }
                }
            }
            div { class: "card diag-card",
                span { class: "muted small", "{tr(\"pepper\")}" }
                if data.pepper_enabled {
                    Badge {
                        label: tr("yes_label").to_string(),
                        tone: Some("success".to_string()),
                    }
                } else {
                    Badge {
                        label: tr("no_label").to_string(),
                        tone: Some("neutral".to_string()),
                    }
                }
            }
            div { class: "card diag-card",
                span { class: "muted small", "{tr(\"ledger_ok\")}" }
                if data.ledger_mismatches.is_empty() {
                    Badge {
                        label: tr("ok").to_string(),
                        tone: Some("success".to_string()),
                    }
                } else {
                    Badge {
                        label: format!("{} {}", data.ledger_mismatches.len(), tr("mismatch")),
                        tone: Some("danger".to_string()),
                    }
                }
            }
            div { class: "card diag-card",
                span { class: "muted small", "{tr(\"invariant_issues\")}" }
                if data.invariant_violations.is_empty() {
                    Badge {
                        label: tr("ok").to_string(),
                        tone: Some("success".to_string()),
                    }
                } else {
                    Badge {
                        label: format!("{} {}", data.invariant_violations.len(), tr("mismatch")),
                        tone: Some("danger".to_string()),
                    }
                }
            }
        }

        SectionCard {
            title: tr("diagnostics").to_string(),
            subtitle: Some(if health_ok { tr("ledger_ok") } else { tr("warning") }),
            div { class: "detail-list",
                div { class: "summary-row",
                    span { "{tr(\"db_path\")}" }
                    strong { class: "mono", dir: "ltr", "{data.db_path}" }
                }
                div { class: "summary-row",
                    span { "{tr(\"data_dir\")}" }
                    strong { class: "mono", dir: "ltr", "{data.data_dir}" }
                }
                div { class: "summary-row",
                    span { "{tr(\"backup_dir\")}" }
                    strong { class: "mono", dir: "ltr", "{data.backup_dir}" }
                }
            }
        }

        if !data.invariant_violations.is_empty() {
            SectionCard { title: tr("invariant_issues").to_string(),
                div { class: "callout danger",
                    for issue in data.invariant_violations.iter() {
                        div { dir: "ltr", "{issue}" }
                    }
                }
            }
        }

        if let Some(anomaly) = &data.clock_anomaly {
            div { class: "callout warning",
                strong { "{tr(\"clock_anomaly\")}" }
                p { dir: "ltr", "{anomaly}" }
            }
        }

        if !data.ledger_mismatches.is_empty() {
            SectionCard { title: tr("ledger_mismatch").to_string(),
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
                            for item in data.ledger_mismatches.iter() {
                                tr { key: "{item.product_id}",
                                    td { "{item.product_name}" }
                                    td { dir: "ltr", "{item.cached_stock}" }
                                    td { dir: "ltr", "{item.ledger_sum}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
