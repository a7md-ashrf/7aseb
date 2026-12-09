use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{
    Badge, EmptyState, FieldError, Modal, PageHeader, SectionCard, Spinner,
};
use crate::platform::clock::format_datetime;
use crate::services::{backup, services};

#[component]
pub fn BackupsPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);

    let tick = use_signal(|| 0u32);
    let mut error = use_signal(|| Option::<String>::None);
    let mut busy = use_signal(|| false);
    let mut restore_target = use_signal(|| Option::<(String, std::path::PathBuf)>::None);
    let mut password = use_signal(String::new);
    let mut restore_error = use_signal(|| Option::<String>::None);

    let settings = state.settings.read().clone();
    let dir = backup::backup_dir(&settings, &services().paths);

    let mut backups = use_resource(move || {
        let _ = tick();
        let settings = state.settings.read().clone();
        async move {
            let paths = services().paths.clone();
            tokio::task::spawn_blocking(move || backup::list(&settings, &paths))
                .await
                .unwrap_or_else(|error| {
                    Err(crate::domain::errors::err_detail(
                        "error.database",
                        error.to_string(),
                    ))
                })
        }
    });

    let mut create = move || {
        if *busy.read() {
            return;
        }
        busy.set(true);
        let settings = state.settings.read().clone();
        let actor = state.actor();
        let result = backup::create_backup(
            &services().db,
            &settings,
            &services().paths,
            "manual",
            actor.as_ref().map(|actor| actor.user_id),
            actor.as_ref().and_then(|actor| actor.shift_id),
        );
        busy.set(false);
        match result {
            Ok(_) => {
                state.ok("backup_created");
                error.set(None);
                backups.restart();
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let mut choose_external = move || {
        let file = rfd::FileDialog::new()
            .add_filter("SQLite backup", &["sqlite3", "sqlite", "db"])
            .pick_file();
        let Some(path) = file else {
            return;
        };
        match backup::validate(&path) {
            Ok(()) => {
                restore_error.set(None);
                password.set(String::new());
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                restore_target.set(Some((name, path)));
            }
            Err(failure) => error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let mut confirm_restore = move || {
        if *busy.read() {
            return;
        }
        let Some((_, path)) = restore_target.read().clone() else {
            return;
        };
        let Some(actor) = state.actor() else {
            return;
        };
        let password_value = password.read().clone();
        if password_value.is_empty() {
            restore_error.set(Some(tr("required").to_string()));
            return;
        }
        busy.set(true);
        restore_error.set(None);
        let settings = state.settings.read().clone();
        // AUD-11: Argon2id + SQLite `Backup::run_to_completion` off the UI thread.
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                backup::restore(
                    &actor,
                    &services.db,
                    services.hasher.as_ref(),
                    &settings,
                    &services.paths,
                    &path,
                    &password_value,
                )
            })
            .await;
            busy.set(false);
            match result {
                Ok(Ok(_)) => {
                    restore_target.set(None);
                    password.set(String::new());
                    // The live DB was just replaced: invalidate the stale
                    // in-memory session and reload state from the restored DB.
                    state.restart_required.set(true);
                    state.clear_session();
                    state.reload_settings();
                    if let Ok(has_users) = services().has_users() {
                        state.has_users.set(has_users);
                    }
                }
                Ok(Err(failure)) => restore_error.set(Some(tr(&failure.key).to_string())),
                Err(_) => restore_error.set(Some(tr("unexpected_error").to_string())),
            }
        });
    };

    let restore_value = restore_target.read().clone();
    let settings_dir = settings.backup_dir.clone();
    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("nav.backups").to_string(),
                subtitle: Some(tr("backup_dir_warning").to_string()),
                actions: rsx! {
                    button {
                        class: "btn btn-secondary",
                        r#type: "button",
                        onclick: move |_| choose_external(),
                        "{tr(\"choose_file\")}"
                    }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        disabled: *busy.read(),
                        onclick: move |_| create(),
                        "{tr(\"backup_now\")}"
                    }
                },
            }

            section { class: "card backup-dir-card",
                div {
                    span { class: "muted small", "{tr(\"backup_dir\")}" }
                    strong { dir: "ltr", "{dir.display()}" }
                }
                if settings_dir.trim().is_empty() {
                    Badge {
                        label: tr("warning").to_string(),
                        tone: Some("warning".to_string()),
                    }
                }
                p { class: "muted small", "{tr(\"backup_dir_warning\")}" }
            }

            FieldError { message: error.read().clone() }

            SectionCard {
                title: tr("backups").to_string(),
                subtitle: Some(format!("{} — {}", tr("backup_retention"), settings.backup_retention)),
                match backups() {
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
                                    title: tr("no_backups").to_string(),
                                    hint: Some(tr("backup_now").to_string()),
                                    icon: Some("database-backup".to_string()),
                                }
                            }
                        } else {
                            rsx! {
                                div { class: "table-wrap",
                                    table { class: "data-table",
                                        thead {
                                            tr {
                                                th { "{tr(\"backup_dir\")}" }
                                                th { "{tr(\"date_time\")}" }
                                                th { "{tr(\"amount\")}" }
                                                th { "{tr(\"actions\")}" }
                                            }
                                        }
                                        tbody {
                                            for item in items.iter() {
                                                {
                                                    let path = item.path.clone();
                                                    let name = item.file_name.clone();
                                                    rsx! {
                                                        tr { key: "{item.file_name}",
                                                            td { dir: "ltr", "{item.file_name}" }
                                                            td { dir: "ltr", "{format_datetime(item.modified_ms)}" }
                                                            td { dir: "ltr", "{backup::format_size(item.size_bytes)}" }
                                                            td {
                                                                button {
                                                                    class: "btn btn-danger btn-sm",
                                                                    r#type: "button",
                                                                    onclick: move |_| {
                                                                        restore_error.set(None);
                                                                        password.set(String::new());
                                                                        restore_target.set(Some((name.clone(), path.clone())));
                                                                    },
                                                                    "{tr(\"restore_backup\")}"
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

            div { class: "callout warning",
                strong { "{tr(\"restore_warning\")}" }
                p { class: "muted small", "{tr(\"safety_copy\")}" }
            }
        }

        if let Some((name, _)) = restore_value {
            Modal {
                title: tr("restore_backup").to_string(),
                on_close: move |_| restore_target.set(None),
                footer: rsx! {
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        onclick: move |_| restore_target.set(None),
                        "{tr(\"cancel\")}"
                    }
                    button {
                        class: "btn btn-danger",
                        r#type: "button",
                        disabled: *busy.read(),
                        onclick: move |_| confirm_restore(),
                        if *busy.read() {
                            "{tr(\"loading\")}"
                        } else {
                            "{tr(\"restore_backup\")}"
                        }
                    }
                },
                div { class: "callout danger",
                    strong { "{tr(\"restore_warning\")}" }
                    p { dir: "ltr", "{name}" }
                }
                label { class: "field",
                    span { "{tr(\"current_password\")}" }
                    input {
                        r#type: "password",
                        autocomplete: "off",
                        value: "{password}",
                        oninput: move |event| password.set(event.value()),
                    }
                }
                FieldError { message: restore_error.read().clone() }
            }
        }

    }
}
