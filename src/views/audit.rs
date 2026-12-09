use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{EmptyState, FieldError, Modal, PageHeader, SectionCard, Spinner};
use crate::data::audit::{AuditEvent, AuditFilter};
use crate::platform::clock::format_datetime;
use crate::services::{reports, services};

#[derive(Clone, PartialEq, Default)]
struct Applied {
    actor_id: Option<i64>,
    action: String,
    from: String,
    to: String,
}

#[component]
pub fn AuditPage() -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);

    let mut actor_input = use_signal(|| Option::<i64>::None);
    let mut action_input = use_signal(String::new);
    let mut from_input = use_signal(String::new);
    let mut to_input = use_signal(String::new);
    let mut applied = use_signal(Applied::default);
    let mut selected = use_signal(|| Option::<AuditEvent>::None);
    let error = use_signal(|| Option::<String>::None);

    let users = state
        .actor()
        .and_then(|actor| reports::users_for_filter(&actor, &services().db).ok())
        .unwrap_or_default();

    let events = use_resource(move || {
        let applied = applied.read().clone();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                let from = if applied.from.trim().is_empty() {
                    None
                } else {
                    Some(crate::platform::clock::parse_date_start(&applied.from)?)
                };
                let to = if applied.to.trim().is_empty() {
                    None
                } else {
                    Some(crate::platform::clock::parse_date_end(&applied.to)?)
                };
                reports::audit_events(
                    &actor,
                    &db,
                    AuditFilter {
                        actor_id: applied.actor_id,
                        action: if applied.action.trim().is_empty() {
                            None
                        } else {
                            Some(applied.action.trim().to_string())
                        },
                        from,
                        to,
                        limit: 1000,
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

    let auth_events = use_resource(move || {
        let applied = applied.read().clone();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || {
                let Some(actor) = actor else {
                    return Ok(Vec::new());
                };
                // AUD-11: honor the page's filters for auth events too.
                let filter = crate::data::audit::AuthEventFilter {
                    actor_id: applied.actor_id,
                    action: if applied.action.trim().is_empty() {
                        None
                    } else {
                        Some(applied.action.clone())
                    },
                    from: crate::platform::clock::parse_date_start(&applied.from).ok(),
                    to: crate::platform::clock::parse_date_end(&applied.to).ok(),
                    limit: 200,
                };
                reports::auth_events(&actor, &db, &filter)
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
        applied.set(Applied {
            actor_id: *actor_input.read(),
            action: action_input.read().clone(),
            from: from_input.read().clone(),
            to: to_input.read().clone(),
        });
    };
    let mut clear = move || {
        actor_input.set(None);
        action_input.set(String::new());
        from_input.set(String::new());
        to_input.set(String::new());
        applied.set(Applied::default());
    };

    let selected_value = selected.read().clone();
    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("audit_log").to_string(),
                subtitle: Some(tr("entity").to_string()),
                actions: rsx! {
                    button { class: "btn btn-secondary", r#type: "button", onclick: move |_| apply(), "{tr(\"refresh\")}" }
                },
            }

            section { class: "card filter-bar",
                div { class: "filter-grid",
                    label { class: "field",
                        span { "{tr(\"actor\")}" }
                        select {
                            value: actor_input.read().as_ref().map(|id| id.to_string()).unwrap_or_default(),
                            onchange: move |event| actor_input.set(event.value().parse::<i64>().ok()),
                            option { value: "", "{tr(\"all_users\")}" }
                            for user in users.iter() {
                                option { key: "{user.id}", value: "{user.id}", "{user.display_name}" }
                            }
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"action\")}" }
                        input {
                            r#type: "text",
                            dir: "ltr",
                            value: "{action_input}",
                            oninput: move |event| action_input.set(event.value()),
                            onkeydown: move |event: KeyboardEvent| {
                                if event.key() == Key::Enter {
                                    event.prevent_default();
                                    apply();
                                }
                            },
                        }
                    }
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
                }
                div { class: "row gap-sm",
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| apply(),
                        "{tr(\"apply\")}"
                    }
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        onclick: move |_| clear(),
                        "{tr(\"clear_filters\")}"
                    }
                }
            }

            FieldError { message: error.read().clone() }

            SectionCard { title: tr("audit_log").to_string(),
                match events() {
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
                                    title: tr("no_events").to_string(),
                                    icon: Some("clipboard-list".to_string()),
                                }
                            }
                        } else {
                            rsx! {
                                div { class: "table-wrap",
                                    table { class: "data-table compact",
                                        thead {
                                            tr {
                                                th { "{tr(\"date_time\")}" }
                                                th { "{tr(\"actor\")}" }
                                                th { "{tr(\"action\")}" }
                                                th { "{tr(\"entity\")}" }
                                                th { "{tr(\"details\")}" }
                                            }
                                        }
                                        tbody {
                                            for event in items.iter().cloned() {
                                                {
                                                    let value = event.clone();
                                                    rsx! {
                                                        tr { key: "{event.id}",
                                                            td { dir: "ltr", "{format_datetime(event.created_at)}" }
                                                            td { {event.actor_name.clone().unwrap_or_else(|| "—".to_string())} }
                                                            td {
                                                                span { class: "mono", "{event.action}" }
                                                            }
                                                            td {
                                                                span { "{event.entity_type}" }
                                                                if let Some(id) = &event.entity_id {
                                                                    span { class: "muted", dir: "ltr", " #{id}" }
                                                                }
                                                            }
                                                            td {
                                                                button {
                                                                    class: "btn btn-ghost btn-sm",
                                                                    r#type: "button",
                                                                    onclick: move |_| selected.set(Some(value.clone())),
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

            SectionCard { title: tr("auth_events").to_string(),
                match auth_events() {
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
                                    title: tr("no_events").to_string(),
                                    icon: Some("clipboard-list".to_string()),
                                }
                            }
                        } else {
                            rsx! {
                                div { class: "table-wrap",
                                    table { class: "data-table compact",
                                        thead {
                                            tr {
                                                th { "{tr(\"date_time\")}" }
                                                th { "{tr(\"username\")}" }
                                                th { "{tr(\"action\")}" }
                                            }
                                        }
                                        tbody {
                                            for (id, _user_id, username, event_type, occurred_at) in items.iter().cloned() {
                                                tr { key: "{id}",
                                                    td { dir: "ltr", "{format_datetime(occurred_at)}" }
                                                    td { {username.clone().unwrap_or_else(|| "—".to_string())} }
                                                    td {
                                                        span { class: "mono", "{event_type}" }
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

        if let Some(event) = selected_value {
            Modal {
                title: tr("details").to_string(),
                wide: true,
                on_close: move |_| selected.set(None),
                div { class: "detail-list",
                    div { class: "summary-row",
                        span { "{tr(\"date_time\")}" }
                        strong { dir: "ltr", "{format_datetime(event.created_at)}" }
                    }
                    div { class: "summary-row",
                        span { "{tr(\"actor\")}" }
                        strong { {event.actor_name.clone().unwrap_or_else(|| "—".to_string())} }
                    }
                    div { class: "summary-row",
                        span { "{tr(\"action\")}" }
                        strong { dir: "ltr", "{event.action}" }
                    }
                    div { class: "summary-row",
                        span { "{tr(\"entity\")}" }
                        strong { "{event.entity_type} #{event.entity_id.clone().unwrap_or_default()}" }
                    }
                }
                if let Some(details) = &event.details_json {
                    pre { class: "json-box",
                        {
                            serde_json::from_str::<serde_json::Value>(details)
                                .ok()
                                .and_then(|value| serde_json::to_string_pretty(&value).ok())
                                .unwrap_or_else(|| details.clone())
                        }
                    }
                }
            }
        }
    }
}
