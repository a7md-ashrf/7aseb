use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{FieldError, PageHeader, SectionCard};
use crate::platform::clock::format_datetime;
use crate::services::{auth, services};

#[component]
pub fn AccountPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let Some(user) = state.user() else {
        return rsx! {
            p { "{tr(\"login_required\")}" }
        };
    };
    let user_id = user.id;

    let mut current_password = use_signal(String::new);
    let mut new_username = use_signal(|| user.username.clone());
    let mut new_display_name = use_signal(|| user.display_name.clone());
    let mut new_password = use_signal(String::new);
    let mut confirm_password = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);
    let mut recovery_password = use_signal(String::new);
    let mut recovery_error = use_signal(|| Option::<String>::None);
    let mut recovery_code = use_signal(|| Option::<String>::None);

    let mut save = move |_| {
        error.set(None);
        let change = auth::CredentialChange {
            current_password: current_password.read().clone(),
            new_username: Some(new_username.read().clone()),
            new_display_name: Some(new_display_name.read().clone()),
            new_password: Some(new_password.read().clone()).filter(|value| !value.is_empty()),
            confirm_password: Some(confirm_password.read().clone()),
        };
        spawn(async move {
            // Argon2 verification must not block the UI thread.
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                auth::change_credentials(&services.db, services.hasher.as_ref(), user_id, change)
            })
            .await;
            match result {
                Ok(Ok(updated)) => {
                    state.session.with_mut(|session| {
                        if let Some(session) = session {
                            session.user = updated;
                        }
                    });
                    current_password.set(String::new());
                    new_password.set(String::new());
                    confirm_password.set(String::new());
                    state.ok("account_updated");
                }
                Ok(Err(failure)) => error.set(Some(tr(&failure.key).to_string())),
                Err(_) => error.set(Some(tr("unexpected_error").to_string())),
            }
        });
    };

    let mut recovery_busy = use_signal(|| false);
    let mut generate = move |_| {
        if *recovery_busy.read() {
            return;
        }
        recovery_error.set(None);
        recovery_busy.set(true);
        let password = recovery_password.read().clone();
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                auth::generate_recovery_code(
                    &services.db,
                    services.hasher.as_ref(),
                    user_id,
                    &password,
                )
            })
            .await;
            match result {
                Ok(Ok(code)) => {
                    recovery_password.set(String::new());
                    recovery_code.set(Some(code));
                    state.ok("recovery_code_created");
                }
                Ok(Err(failure)) => recovery_error.set(Some(tr(&failure.key).to_string())),
                Err(_) => recovery_error.set(Some(tr("unexpected_error").to_string())),
            }
            recovery_busy.set(false);
        });
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("account_settings").to_string(),
                subtitle: Some(tr("credentials_hint").to_string()),
            }
            div { class: "grid two-col",
                SectionCard { title: tr("nav.account").to_string(),
                    div { class: "user-profile",
                        div { class: "avatar large",
                            "{user.display_name.chars().next().unwrap_or('7')}"
                        }
                        div {
                            h3 { "{user.display_name}" }
                            p { class: "muted", dir: "ltr", "@{user.username}" }
                        }
                    }
                    dl { class: "detail-list",
                        div {
                            dt { "{tr(\"created_at\")}" }
                            dd { dir: "ltr", "{format_datetime(user.created_at)}" }
                        }
                        if let Some(last) = user.last_login_at {
                            div {
                                dt { "{tr(\"last_login\")}" }
                                dd { dir: "ltr", "{format_datetime(last)}" }
                            }
                        }
                    }
                }
                SectionCard { title: tr("change_password").to_string(),
                    form {
                        class: "stack",
                        onsubmit: move |event| {
                            event.prevent_default();
                            save(());
                        },
                        if state.is_admin() {
                            div { class: "grid two-col tight",
                                label { class: "field",
                                    span { "{tr(\"username\")}" }
                                    input {
                                        r#type: "text",
                                        dir: "ltr",
                                        value: "{new_username}",
                                        oninput: move |event| new_username.set(event.value()),
                                    }
                                }
                                label { class: "field",
                                    span { "{tr(\"display_name\")}" }
                                    input {
                                        r#type: "text",
                                        value: "{new_display_name}",
                                        oninput: move |event| new_display_name.set(event.value()),
                                    }
                                }
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"current_password\")}" }
                            input {
                                r#type: "password",
                                dir: "ltr",
                                value: "{current_password}",
                                autocomplete: "current-password",
                                oninput: move |event| current_password.set(event.value()),
                            }
                        }
                        div { class: "grid two-col tight",
                            label { class: "field",
                                span { "{tr(\"new_password\")}" }
                                input {
                                    r#type: "password",
                                    dir: "ltr",
                                    value: "{new_password}",
                                    autocomplete: "new-password",
                                    oninput: move |event| new_password.set(event.value()),
                                }
                            }
                            label { class: "field",
                                span { "{tr(\"confirm_new_password\")}" }
                                input {
                                    r#type: "password",
                                    dir: "ltr",
                                    value: "{confirm_password}",
                                    autocomplete: "new-password",
                                    oninput: move |event| confirm_password.set(event.value()),
                                }
                            }
                        }
                        FieldError { message: error.read().clone() }
                        div { class: "row end",
                            button { class: "btn btn-primary", r#type: "submit",
                                "{tr(\"save_changes\")}"
                            }
                        }
                    }
                }
            }
            SectionCard {
                title: tr("generate_recovery_code").to_string(),
                subtitle: Some(tr("generate_recovery_desc").to_string()),
                div { class: "stack",
                    if let Some(code) = recovery_code.read().clone() {
                        div { class: "recovery-inline",
                            code { dir: "ltr", "{code}" }
                        }
                        p { class: "warning-note", "{tr(\"recovery_code_warning\")}" }
                    }
                    form {
                        class: "inline-form",
                        onsubmit: move |event| {
                            event.prevent_default();
                            generate(());
                        },
                        label { class: "field grow",
                            span { "{tr(\"current_password\")}" }
                            input {
                                r#type: "password",
                                dir: "ltr",
                                value: "{recovery_password}",
                                oninput: move |event| recovery_password.set(event.value()),
                            }
                        }
                        button {
                            class: "btn btn-secondary",
                            r#type: "submit",
                            disabled: *recovery_busy.read(),
                            "{tr(\"generate_recovery\")}"
                        }
                    }
                    FieldError { message: recovery_error.read().clone() }
                    p { class: "muted small", "{tr(\"security_hint\")}" }
                }
            }
            p { class: "muted small", "{tr(\"app_version\")}: {crate::services::APP_VERSION}" }
        }
    }
}
