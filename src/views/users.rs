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
    ForceLogout,
    ToggleRole,
}

impl UserAction {
    fn title(self, lang: crate::i18n::Language) -> String {
        match self {
            UserAction::ToggleActive => crate::i18n::t(lang, "activate"),
            UserAction::ResetPassword => crate::i18n::t(lang, "reset_user_password"),
            UserAction::ForceLogout => crate::i18n::t(lang, "force_logout"),
            UserAction::ToggleRole => crate::i18n::t(lang, "role"),
        }
    }

    fn danger(self) -> bool {
        matches!(self, UserAction::ForceLogout)
    }
}

#[component]
pub fn UsersPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);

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
        match users::create(
            &actor,
            &services().db,
            services().hasher.as_ref(),
            &username_value,
            &name_value,
            role_value,
        ) {
            Ok((user, temporary)) => {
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
            Err(failure) => {
                busy.set(false);
                modal_error.set(Some(tr(&failure.key).to_string()));
            }
        }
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
            UserAction::ResetPassword => {
                match users::reset_password(
                    &actor,
                    &services().db,
                    services().hasher.as_ref(),
                    target.id,
                ) {
                    Ok(password) => {
                        action_target.set(None);
                        temp_password.set(Some((target.username.clone(), password)));
                        state.ok("password_reset_done");
                        list.restart();
                    }
                    Err(failure) => {
                        action_target.set(None);
                        error.set(Some(tr(&failure.key).to_string()));
                    }
                }
            }
            UserAction::ForceLogout => {
                match users::force_logout(&actor, &services().db, target.id) {
                    Ok(closed) => {
                        action_target.set(None);
                        if closed {
                            state.ok("shift_ended");
                        } else {
                            state.ok("no_active_shift");
                        }
                        list.restart();
                    }
                    Err(failure) => {
                        action_target.set(None);
                        error.set(Some(tr(&failure.key).to_string()));
                    }
                }
            }
            UserAction::ToggleRole => {
                let role = if target.role == Role::Admin {
                    Role::Cashier
                } else {
                    Role::Admin
                };
                match users::set_role(&actor, &services().db, target.id, role) {
                    Ok(()) => {
                        action_target.set(None);
                        state.ok("saved");
                        list.restart();
                    }
                    Err(failure) => {
                        action_target.set(None);
                        error.set(Some(tr(&failure.key).to_string()));
                    }
                }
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
                    EmptyState { title: tr(&failure.key).to_string(), hint: failure.detail.clone() }
                },
                Some(Ok(items)) => {
                    if items.is_empty() {
                        rsx! {
                            EmptyState { title: tr("no_data").to_string() }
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
                    label { class: "field span-2",
                        span { "{tr(\"role\")}" }
                        select {
                            value: new_role.read().as_str(),
                            onchange: move |event| new_role.set(Role::parse(&event.value())),
                            option { value: "cashier", "{tr(\"cashier_role\")}" }
                            option { value: "admin", "{tr(\"admin\")}" }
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
                    UserAction::ForceLogout => tr("close_shift_confirm").to_string(),
                    UserAction::ToggleRole => tr("are_you_sure").to_string(),
                };
                rsx! {
                    ConfirmDialog {
                        title: action.title(lang),
                        message,
                        confirm_label: tr("confirm").to_string(),
                        danger: action.danger(),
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
    lang: crate::i18n::Language,
    on_action: EventHandler<(User, UserAction)>,
) -> Element {
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let toggle = user.clone();
    let reset = user.clone();
    let force = user.clone();
    let role = user.clone();
    let active = user.is_active;
    let role_value = user.role;
    let locked = user
        .locked_until
        .map(|until| until > crate::platform::clock::now_ms())
        .unwrap_or(false);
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
                if role_value == Role::Admin {
                    Badge {
                        label: tr("admin").to_string(),
                        tone: Some("info".to_string()),
                    }
                } else {
                    Badge {
                        label: tr("cashier_role").to_string(),
                        tone: Some("neutral".to_string()),
                    }
                }
            }
            td {
                if locked {
                    Badge {
                        label: tr("auth.locked").to_string(),
                        tone: Some("danger".to_string()),
                    }
                } else if active {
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
                        onclick: move |_| on_action.call((reset.clone(), UserAction::ResetPassword)),
                        "{tr(\"reset_password\")}"
                    }
                    button {
                        class: "btn btn-ghost btn-sm",
                        r#type: "button",
                        onclick: move |_| on_action.call((role.clone(), UserAction::ToggleRole)),
                        if role_value == Role::Admin {
                            "{tr(\"cashier_role\")}"
                        } else {
                            "{tr(\"admin\")}"
                        }
                    }
                    button {
                        class: "btn btn-ghost btn-sm",
                        r#type: "button",
                        onclick: move |_| on_action.call((force.clone(), UserAction::ForceLogout)),
                        "{tr(\"force_logout\")}"
                    }
                }
            }
        }
    }
}
