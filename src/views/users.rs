use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{
    Badge, ConfirmDialog, EmptyState, FieldError, Modal, PageHeader, SectionCard, Spinner,
};
use crate::domain::user::{Role, User};
use crate::platform::clock::format_datetime;
use crate::services::{services, users};

#[derive(Clone, Copy, PartialEq, Eq)]
enum UserAction {
    ToggleActive,
    ResetPassword,
    ChangeRole,
}

impl UserAction {
    fn title(self, lang: crate::i18n::Language, target_is_active: bool) -> String {
        match self {
            UserAction::ToggleActive if target_is_active => crate::i18n::t(lang, "deactivate"),
            UserAction::ToggleActive => crate::i18n::t(lang, "activate"),
            UserAction::ResetPassword => crate::i18n::t(lang, "reset_user_password"),
            UserAction::ChangeRole => crate::i18n::t(lang, "change_role"),
        }
    }

    fn danger(self, target_is_active: bool) -> bool {
        matches!(self, UserAction::ToggleActive) && target_is_active
    }
}

#[component]
pub fn UsersPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let current_user_id = state.user().map(|u| u.id);

    let tick = use_signal(|| 0u32);
    let mut error = use_signal(|| Option::<String>::None);
    let mut show_new = use_signal(|| false);
    let mut new_username = use_signal(String::new);
    let mut new_name = use_signal(String::new);
    let mut new_role = use_signal(|| Role::Cashier);
    let mut modal_error = use_signal(|| Option::<String>::None);
    let mut busy = use_signal(|| false);
    let mut temp_password = use_signal(|| Option::<(String, String)>::None);
    let mut action_target = use_signal(|| Option::<(User, UserAction)>::None);

    let mut list = use_resource(move || {
        let _ = tick();
        async move {
            let db = services().db.clone();
            let actor = state.actor();
            tokio::task::spawn_blocking(move || match actor {
                Some(actor) => users::list(&actor, &db),
                None => Ok(Vec::new()),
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

    let mut create = move || {
        if *busy.read() {
            return;
        }
        let Some(actor) = state.actor() else {
            return;
        };
        busy.set(true);
        let username_value = new_username.read().clone();
        let name_value = new_name.read().clone();
        let role_value = *new_role.read();
        // AUD-11: Argon2id `hash` off the UI thread.
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                users::create(
                    &actor,
                    &services.db,
                    services.hasher.as_ref(),
                    &username_value,
                    &name_value,
                    role_value,
                )
            })
            .await;
            match result {
                Ok(Ok((user, temporary))) => {
                    busy.set(false);
                    show_new.set(false);
                    new_username.set(String::new());
                    new_name.set(String::new());
                    new_role.set(Role::Cashier);
                    modal_error.set(None);
                    temp_password.set(Some((user.username, temporary)));
                    state.ok("user_created");
                    list.restart();
                }
                Ok(Err(failure)) => {
                    busy.set(false);
                    modal_error.set(Some(tr(&failure.key).to_string()));
                }
                Err(_) => {
                    busy.set(false);
                    modal_error.set(Some(tr("unexpected_error").to_string()));
                }
            }
        });
    };

    let mut run_action = move || {
        if *busy.read() {
            return;
        }
        let Some((target, action)) = action_target.read().clone() else {
            return;
        };
        let Some(actor) = state.actor() else {
            return;
        };
        busy.set(true);
        match action {
            UserAction::ToggleActive => {
                match users::set_active(&actor, &services().db, target.id, !target.is_active) {
                    Ok(()) => {
                        action_target.set(None);
                        if target.is_active {
                            state.ok("user_deactivated");
                        } else {
                            state.ok("user_activated");
                        }
                        list.restart();
                    }
                    Err(failure) => {
                        action_target.set(None);
                        error.set(Some(tr(&failure.key).to_string()));
                    }
                }
            }
            UserAction::ChangeRole => {
                let next_role = if target.role.is_admin() {
                    Role::Cashier
                } else {
                    Role::Admin
                };
                match users::update_user(
                    &actor,
                    &services().db,
                    target.id,
                    &target.username,
                    &target.display_name,
                    next_role,
                ) {
                    Ok(_) => {
                        action_target.set(None);
                        state.ok("role_changed");
                        list.restart();
                    }
                    Err(failure) => {
                        action_target.set(None);
                        error.set(Some(tr(&failure.key).to_string()));
                    }
                }
            }
            UserAction::ResetPassword => {
                // AUD-11: Argon2id `hash` off the UI thread.
                let target_id = target.id;
                let target_username = target.username.clone();
                spawn(async move {
                    let result = tokio::task::spawn_blocking(move || {
                        let services = services();
                        users::reset_password(
                            &actor,
                            &services.db,
                            services.hasher.as_ref(),
                            target_id,
                        )
                    })
                    .await;
                    match result {
                        Ok(Ok(password)) => {
                            action_target.set(None);
                            temp_password.set(Some((target_username, password)));
                            state.ok("password_reset_done");
                            list.restart();
                        }
                        Ok(Err(failure)) => {
                            action_target.set(None);
                            error.set(Some(tr(&failure.key).to_string()));
                        }
                        Err(_) => {
                            action_target.set(None);
                            error.set(Some(tr("unexpected_error").to_string()));
                        }
                    }
                    busy.set(false);
                });
                return;
            }
        }
        busy.set(false);
    };

    let action_value = action_target.read().clone();
    let temp_value = temp_password.read().clone();
    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("user_management").to_string(),
                subtitle: Some(tr("nav.users").to_string()),
                actions: rsx! {
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| {
                            modal_error.set(None);
                            show_new.set(true);
                        },
                        "{tr(\"new_user\")}"
                    }
                },
            }

            FieldError { message: error.read().clone() }

            match list() {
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
                                title: tr("no_data").to_string(),
                                icon: Some("users".to_string()),
                            }
                        }
                    } else {
                        rsx! {
                            SectionCard { title: format!("{} {}", items.len(), tr("users_count")),
                                div { class: "table-wrap",
                                    table { class: "data-table",
                                        thead {
                                            tr {
                                                th { "{tr(\"display_name\")}" }
                                                th { "{tr(\"username\")}" }
                                                th { "{tr(\"role\")}" }
                                                th { "{tr(\"status\")}" }
                                                th { "{tr(\"last_login\")}" }
                                                th { "{tr(\"actions\")}" }
                                            }
                                        }
                                        tbody {
                                            for user in items.iter().cloned() {
                                                UserRow {
                                                    key: "{user.id}",
                                                    user,
                                                    current_user_id,
                                                    lang,
                                                    on_action: move |(target, action)| action_target.set(Some((target, action))),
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

        if *show_new.read() {
            Modal {
                title: tr("new_user").to_string(),
                on_close: move |_| show_new.set(false),
                footer: rsx! {
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        onclick: move |_| show_new.set(false),
                        "{tr(\"cancel\")}"
                    }
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        disabled: *busy.read(),
                        onclick: move |_| create(),
                        "{tr(\"create\")}"
                    }
                },
                div { class: "form-grid",
                    label { class: "field",
                        span { "{tr(\"display_name\")}" }
                        input {
                            r#type: "text",
                            value: "{new_name}",
                            oninput: move |event| new_name.set(event.value()),
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"username\")}" }
                        input {
                            r#type: "text",
                            dir: "ltr",
                            autocomplete: "off",
                            value: "{new_username}",
                            oninput: move |event| new_username.set(event.value()),
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"role\")}" }
                        select {
                            value: new_role.read().as_str(),
                            onchange: move |event| {
                                if let Some(role) = Role::parse(&event.value()) {
                                    new_role.set(role);
                                }
                            },
                            option { value: "cashier", "{tr(\"role.cashier\")}" }
                            option { value: "admin", "{tr(\"role.admin\")}" }
                        }
                    }
                }
                p { class: "muted small", "{tr(\"temp_password_warning\")}" }
                FieldError { message: modal_error.read().clone() }
            }
        }

        if let Some((name, password)) = temp_value {
            Modal {
                title: tr("temp_password").to_string(),
                on_close: move |_| temp_password.set(None),
                footer: rsx! {
                    button {
                        class: "btn btn-primary",
                        r#type: "button",
                        onclick: move |_| temp_password.set(None),
                        "{tr(\"close\")}"
                    }
                },
                p { class: "muted", "{tr(\"temp_password_warning\")}" }
                div { class: "secret-box",
                    div {
                        span { class: "muted small", "{tr(\"username\")}" }
                        strong { dir: "ltr", "{name}" }
                    }
                    div {
                        span { class: "muted small", "{tr(\"temp_password\")}" }
                        strong { dir: "ltr", "{password}" }
                    }
                }
            }
        }

        if let Some((target, action)) = action_value {
            {
                let message = match action {
                    UserAction::ToggleActive => {
                        if target.is_active {
                            tr("are_you_sure").to_string()
                        } else {
                            tr("activate").to_string()
                        }
                    }
                    UserAction::ResetPassword => tr("reset_password_warning").to_string(),
                    UserAction::ChangeRole => tr("change_role_warning").to_string(),
                };
                rsx! {
                    ConfirmDialog {
                        title: action.title(lang, target.is_active),
                        message,
                        confirm_label: tr("confirm").to_string(),
                        danger: action.danger(target.is_active),
                        on_confirm: move |_| run_action(),
                        on_cancel: move |_| action_target.set(None),
                    }
                }
            }
        }
    }
}

#[component]
fn UserRow(
    user: User,
    current_user_id: Option<i64>,
    lang: crate::i18n::Language,
    on_action: EventHandler<(User, UserAction)>,
) -> Element {
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let toggle = user.clone();
    let reset = user.clone();
    let active = user.is_active;
    let is_self = Some(user.id) == current_user_id;
    rsx! {
        tr {
            td {
                strong { "{user.display_name}" }
                if user.must_change_password {
                    div { class: "muted small", "{tr(\"must_change\")}" }
                }
            }
            td { dir: "ltr", "{user.username}" }
            td {
                Badge {
                    label: tr(if user.role.is_admin() { "role.admin" } else { "role.cashier" }).to_string(),
                    tone: Some(if user.role.is_admin() { "info" } else { "neutral" }.to_string()),
                }
            }
            td {
                if active {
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
                if let Some(last) = user.last_login_at {
                    span { dir: "ltr", "{format_datetime(last)}" }
                } else {
                    span { class: "muted", "—" }
                }
            }
            td {
                if is_self {
                    span { class: "muted", "—" }
                } else {
                    div { class: "row gap-xs wrap",
                        if active {
                            button {
                                class: "btn btn-ghost btn-sm",
                                r#type: "button",
                                onclick: move |_| on_action.call((toggle.clone(), UserAction::ToggleActive)),
                                "{tr(\"deactivate\")}"
                            }
                        } else {
                            button {
                                class: "btn btn-ghost btn-sm",
                                r#type: "button",
                                onclick: move |_| on_action.call((toggle.clone(), UserAction::ToggleActive)),
                                "{tr(\"activate\")}"
                            }
                        }
                        button {
                            class: "btn btn-ghost btn-sm",
                            r#type: "button",
                            onclick: {
                                let role_target = user.clone();
                                move |_| on_action.call((role_target.clone(), UserAction::ChangeRole))
                            },
                            "{tr(\"change_role\")}"
                        }
                        button {
                            class: "btn btn-ghost btn-sm",
                            r#type: "button",
                            onclick: move |_| on_action.call((reset.clone(), UserAction::ResetPassword)),
                            "{tr(\"reset_password\")}"
                        }
                    }
                }
            }
        }
    }
}
