use dioxus::prelude::*;
use dioxus::router::Navigator;

use crate::app::AppState;
use crate::components::ui::{FieldError, Icon, Modal};
use crate::domain::errors::AppError;
use crate::domain::money::parse_amount;
use crate::domain::shift::Shift;
use crate::i18n::{t, Language};
use crate::routes::Route;
use crate::services::{auth, services};

#[component]
pub fn SetupForm() -> Element {
    let mut state = use_context::<AppState>();
    let navigator = use_navigator();
    let lang = state.lang();
    let tr = move |key: &str| t(lang, key);
    let mut username = use_signal(String::new);
    let mut display_name = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut confirm = use_signal(String::new);
    let mut with_recovery = use_signal(|| true);
    let mut error = use_signal(|| Option::<String>::None);
    let mut recovery_code = use_signal(|| Option::<String>::None);
    let mut show_password = use_signal(|| false);
    let already_setup = *state.has_users.read();

    if already_setup && recovery_code.read().is_none() {
        return rsx! {
            div { class: "auth-card",
                h2 { "{tr(\"setup\")}" }
                p { class: "muted", "{tr(\"error.setup_completed\")}" }
                button {
                    class: "btn btn-primary btn-block",
                    r#type: "button",
                    onclick: move |_| {
                        navigator.push(Route::Login {});
                    },
                    "{tr(\"login_button\")}"
                }
            }
        };
    }

    if let Some(code) = recovery_code.read().clone() {
        return rsx! {
            RecoveryCodeCard {
                code,
                on_continue: move |_| {
                    state.has_users.set(true);
                    navigator.push(Route::Login {});
                },
            }
        };
    }

    let mut submit = move |_| {
        error.set(None);
        let name = username.read().clone();
        let display = display_name.read().clone();
        let secret = password.read().clone();
        let confirmation = confirm.read().clone();
        let with_recovery = *with_recovery.read();
        spawn(async move {
            // Argon2 is deliberately slow; keep it off the UI thread.
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                auth::setup_first_user(
                    &services.db,
                    services.hasher.as_ref(),
                    &name,
                    &display,
                    &secret,
                    &confirmation,
                    with_recovery,
                )
            })
            .await;
            match result {
                Ok(Ok(setup)) => {
                    state.reload_settings();
                    state.ok("setup_completed");
                    match setup.recovery_code {
                        // Keep `has_users` false while the one-time recovery
                        // code is shown; flipping it would unmount this form
                        // before the user can copy the code. `RecoveryCodeCard`
                        // sets it in `on_continue`.
                        Some(code) => recovery_code.set(Some(code)),
                        None => {
                            state.has_users.set(true);
                            navigator.push(Route::Login {});
                        }
                    }
                }
                Ok(Err(failure)) => error.set(Some(tr(&failure.key).to_string())),
                Err(_) => error.set(Some(tr("unexpected_error").to_string())),
            }
        });
    };

    rsx! {
        div { class: "auth-card",
            div { class: "auth-card-head",
                span { class: "eyebrow", "{tr(\"app_name\")}" }
                h2 { "{tr(\"setup_title\")}" }
                p { class: "muted", "{tr(\"setup_subtitle\")}" }
            }
            form {
                class: "stack",
                "data-testid": "setup-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    submit(());
                },
                label { class: "field",
                    span { "{tr(\"display_name\")}" }
                    input {
                        r#type: "text",
                        value: "{display_name}",
                        autocomplete: "name",
                        placeholder: "أحمد أشرف",
                        oninput: move |event| display_name.set(event.value()),
                    }
                }
                label { class: "field",
                    span { "{tr(\"username\")}" }
                    input {
                        r#type: "text",
                        dir: "ltr",
                        value: "{username}",
                        autocomplete: "username",
                        autocapitalize: "none",
                        placeholder: "ahmed",
                        oninput: move |event| username.set(event.value()),
                    }
                    small { class: "field-hint", "{tr(\"error.username_chars\")}" }
                }
                label { class: "field",
                    span { "{tr(\"password\")}" }
                    div { class: "input-with-action",
                        input {
                            r#type: if *show_password.read() { "text" } else { "password" },
                            dir: "ltr",
                            value: "{password}",
                            autocomplete: "new-password",
                            oninput: move |event| password.set(event.value()),
                        }
                        button {
                            class: "input-action",
                            r#type: "button",
                            onclick: move |_| show_password.toggle(),
                            if *show_password.read() {
                                "{tr(\"hide_password\")}"
                            } else {
                                "{tr(\"show_password\")}"
                            }
                        }
                    }
                    small { class: "field-hint", "{tr(\"error.password_short\")}" }
                }
                label { class: "field",
                    span { "{tr(\"confirm_password\")}" }
                    input {
                        r#type: if *show_password.read() { "text" } else { "password" },
                        dir: "ltr",
                        value: "{confirm}",
                        autocomplete: "new-password",
                        oninput: move |event| confirm.set(event.value()),
                    }
                }
                label { class: "check-row",
                    input {
                        r#type: "checkbox",
                        checked: *with_recovery.read(),
                        onchange: move |event| with_recovery.set(event.checked()),
                    }
                    span { "{tr(\"generate_recovery_code\")}" }
                }
                FieldError { message: error.read().clone() }
                button {
                    class: "btn btn-primary btn-block btn-lg",
                    r#type: "submit",
                    "{tr(\"setup\")}"
                }
            }
        }
    }
}

#[component]
pub(crate) fn RecoveryCodeCard(code: String, on_continue: EventHandler<()>) -> Element {
    let state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| t(lang, key);
    let mut copied = use_signal(|| false);
    let code_for_copy = code.clone();
    rsx! {
        div { class: "auth-card recovery-card",
            div { class: "recovery-icon",
                Icon { name: "key-round", size: 28 }
            }
            h2 { "{tr(\"recovery_code\")}" }
            p { class: "muted", "{tr(\"recovery_code_warning\")}" }
            code { class: "recovery-code", dir: "ltr", "{code}" }
            div { class: "row gap-sm",
                button {
                    class: "btn btn-secondary",
                    r#type: "button",
                    onclick: move |_| {
                        let script = format!(
                            "const t=document.createElement('textarea');t.value='{}';document.body.appendChild(t);t.select();document.execCommand('copy');t.remove();",
                            code_for_copy,
                        );
                        let _ = document::eval(&script);
                        copied.set(true);
                    },
                    if *copied.read() {
                        "{tr(\"code_copied\")}"
                    } else {
                        "{tr(\"copy_code\")}"
                    }
                }
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    onclick: move |_| on_continue.call(()),
                    "{tr(\"continue_label\")}"
                }
            }
            p { class: "warning-note", "{tr(\"recovery_code_warning\")}" }
        }
    }
}

fn apply_login_result(
    mut state: AppState,
    navigator: Navigator,
    result: Result<auth::LoginOutcome, AppError>,
    mut error: Signal<Option<String>>,
    mut active_shift: Signal<Option<Shift>>,
    lang: Language,
) {
    match result {
        Ok(auth::LoginOutcome::LoggedIn(session)) => {
            state.clear_session();
            state.session.set(Some(session));
            state.touch();
            navigator.push(Route::Dashboard {});
        }
        Ok(auth::LoginOutcome::MustChangePassword(user)) => {
            state.clear_session();
            state.pending_user.set(Some(user));
            navigator.push(Route::ChangePassword {});
        }
        Ok(auth::LoginOutcome::ActiveShift(shift)) => {
            active_shift.set(Some(shift));
        }
        Err(failure) => {
            error.set(Some(t(lang, &failure.key).to_string()));
        }
    }
}

#[component]
pub fn LoginForm() -> Element {
    let state = use_context::<AppState>();
    let navigator = use_navigator();
    let lang = state.lang();
    let tr = move |key: &str| t(lang, key);
    let cash_drawer = state.settings.read().cash_drawer_enabled;
    let mut username = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut opening_float = use_signal(|| "0".to_string());
    let mut show_password = use_signal(|| false);
    let mut error = use_signal(|| Option::<String>::None);
    let mut active_shift = use_signal(|| Option::<Shift>::None);
    let mut approval_error = use_signal(|| Option::<String>::None);

    let mut do_login = move || {
        error.set(None);
        approval_error.set(None);
        let float_minor = if cash_drawer {
            let Some(float) = parse_amount(&opening_float.read()) else {
                error.set(Some(tr("error.invalid_amount").to_string()));
                return;
            };
            float.minor()
        } else {
            0
        };
        let name = username.read().clone();
        let secret = password.read().clone();
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                auth::login(
                    &services.db,
                    services.hasher.as_ref(),
                    &name,
                    &secret,
                    float_minor,
                )
            })
            .await;
            match result {
                Ok(result) => {
                    apply_login_result(state, navigator, result, error, active_shift, lang)
                }
                Err(_) => error.set(Some(t(lang, "unexpected_error").to_string())),
            }
        });
    };

    let force_end = move |_| {
        approval_error.set(None);
        let float_minor = if cash_drawer {
            let Some(float) = parse_amount(&opening_float.read()) else {
                approval_error.set(Some(tr("error.invalid_amount").to_string()));
                return;
            };
            float.minor()
        } else {
            0
        };
        let name = username.read().clone();
        let secret = password.read().clone();
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                auth::force_end_active_shift(
                    &services.db,
                    services.hasher.as_ref(),
                    &name,
                    &secret,
                )?;
                auth::login(
                    &services.db,
                    services.hasher.as_ref(),
                    &name,
                    &secret,
                    float_minor,
                )
            })
            .await;
            match result {
                Ok(Ok(result)) => {
                    active_shift.set(None);
                    apply_login_result(state, navigator, Ok(result), error, active_shift, lang);
                }
                Ok(Err(failure)) => approval_error.set(Some(tr(&failure.key).to_string())),
                Err(_) => approval_error.set(Some(tr("unexpected_error").to_string())),
            }
        });
    };

    let shift_for_modal = active_shift.read().clone();
    rsx! {
        div { class: "auth-card",
            div { class: "auth-card-head",
                span { class: "eyebrow", "{tr(\"app_name\")}" }
                h2 { "{tr(\"login\")}" }
                p { class: "muted", "{tr(\"login_subtitle\")}" }
            }
            form {
                class: "stack",
                "data-testid": "login-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    do_login();
                },
                label { class: "field",
                    span { "{tr(\"username\")}" }
                    input {
                        r#type: "text",
                        dir: "ltr",
                        value: "{username}",
                        autocomplete: "username",
                        autocapitalize: "none",
                        autofocus: true,
                        placeholder: "ahmed",
                        oninput: move |event| username.set(event.value()),
                    }
                }
                label { class: "field",
                    span { "{tr(\"password\")}" }
                    div { class: "input-with-action",
                        input {
                            r#type: if *show_password.read() { "text" } else { "password" },
                            dir: "ltr",
                            value: "{password}",
                            autocomplete: "current-password",
                            oninput: move |event| password.set(event.value()),
                        }
                        button {
                            class: "input-action",
                            r#type: "button",
                            onclick: move |_| show_password.toggle(),
                            if *show_password.read() {
                                "{tr(\"hide_password\")}"
                            } else {
                                "{tr(\"show_password\")}"
                            }
                        }
                    }
                }
                if cash_drawer {
                    label { class: "field",
                        span { "{tr(\"opening_float\")}" }
                        input {
                            r#type: "text",
                            inputmode: "numeric",
                            dir: "ltr",
                            value: "{opening_float}",
                            oninput: move |event| opening_float.set(event.value()),
                        }
                        small { class: "field-hint", "{tr(\"opening_float_hint\")}" }
                    }
                }
                FieldError { message: error.read().clone() }
                button {
                    class: "btn btn-primary btn-block btn-lg",
                    r#type: "submit",
                    "{tr(\"login_button\")}"
                }
            }
            div { class: "auth-links",
                button {
                    class: "link-btn",
                    r#type: "button",
                    onclick: move |_| {
                        navigator.push(Route::Forgot {});
                    },
                    "{tr(\"forgot_password\")}"
                }
            }
        }
        if let Some(shift) = shift_for_modal {
            Modal {
                title: tr("auth.active_shift").to_string(),
                on_close: move |_| active_shift.set(None),
                footer: rsx! {
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        onclick: move |_| active_shift.set(None),
                        "{tr(\"cancel\")}"
                    }
                    button { class: "btn btn-danger", r#type: "button", onclick: force_end, "{tr(\"force_end_shift\")}" }
                },
                div { class: "stack",
                    p { class: "muted", "{tr(\"auth.active_shift_desc\")}" }
                    div { class: "info-grid",
                        div {
                            span { class: "muted small", "{tr(\"user\")}" }
                            strong { "{shift.user_name}" }
                        }
                        div {
                            span { class: "muted small", "{tr(\"opened_at\")}" }
                            strong { dir: "ltr",
                                "{crate::platform::clock::format_datetime(shift.started_at)}"
                            }
                        }
                    }
                    p { class: "muted small", "{tr(\"force_end_shift_desc\")}" }
                    FieldError { message: approval_error.read().clone() }
                }
            }
        }
    }
}

#[component]
pub fn ForgotForm() -> Element {
    let mut state = use_context::<AppState>();
    let navigator = use_navigator();
    let lang = state.lang();
    let tr = move |key: &str| t(lang, key);
    let mut username = use_signal(String::new);
    let mut code = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut confirm = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);

    let mut submit = move |_| {
        error.set(None);
        let name = username.read().clone();
        let code_value = code.read().clone();
        let secret = password.read().clone();
        let confirmation = confirm.read().clone();
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                auth::reset_with_recovery(
                    &services.db,
                    services.hasher.as_ref(),
                    &name,
                    &code_value,
                    &secret,
                    &confirmation,
                )
            })
            .await;
            match result {
                Ok(Ok(())) => {
                    state.ok("password_changed");
                    navigator.push(Route::Login {});
                }
                Ok(Err(failure)) => error.set(Some(tr(&failure.key).to_string())),
                Err(_) => error.set(Some(tr("unexpected_error").to_string())),
            }
        });
    };

    rsx! {
        div { class: "auth-card",
            div { class: "auth-card-head",
                span { class: "eyebrow", "{tr(\"app_name\")}" }
                h2 { "{tr(\"forgot_password\")}" }
                p { class: "muted", "{tr(\"forgot_password_desc\")}" }
            }
            form {
                class: "stack",
                onsubmit: move |event| {
                    event.prevent_default();
                    submit(());
                },
                label { class: "field",
                    span { "{tr(\"username\")}" }
                    input {
                        r#type: "text",
                        dir: "ltr",
                        value: "{username}",
                        autocomplete: "username",
                        autocapitalize: "none",
                        oninput: move |event| username.set(event.value()),
                    }
                }
                label { class: "field",
                    span { "{tr(\"recovery_code\")}" }
                    input {
                        r#type: "text",
                        dir: "ltr",
                        value: "{code}",
                        placeholder: "{tr(\"recovery_code_hint\")}",
                        oninput: move |event| code.set(event.value()),
                    }
                }
                label { class: "field",
                    span { "{tr(\"new_password\")}" }
                    input {
                        r#type: "password",
                        dir: "ltr",
                        value: "{password}",
                        autocomplete: "new-password",
                        oninput: move |event| password.set(event.value()),
                    }
                }
                label { class: "field",
                    span { "{tr(\"confirm_new_password\")}" }
                    input {
                        r#type: "password",
                        dir: "ltr",
                        value: "{confirm}",
                        autocomplete: "new-password",
                        oninput: move |event| confirm.set(event.value()),
                    }
                }
                FieldError { message: error.read().clone() }
                button {
                    class: "btn btn-primary btn-block btn-lg",
                    r#type: "submit",
                    "{tr(\"reset_password\")}"
                }
            }
            div { class: "auth-links",
                button {
                    class: "link-btn",
                    r#type: "button",
                    onclick: move |_| {
                        navigator.push(Route::Login {});
                    },
                    "{tr(\"back\")}"
                }
            }
        }
    }
}

#[component]
pub fn ChangePasswordForm() -> Element {
    let mut state = use_context::<AppState>();
    let navigator = use_navigator();
    let lang = state.lang();
    let tr = move |key: &str| t(lang, key);
    let mut password = use_signal(String::new);
    let mut confirm = use_signal(String::new);
    let mut error = use_signal(|| Option::<String>::None);

    let pending = state.pending_user.read().clone();
    let Some(user) = pending else {
        return rsx! {
            div { class: "auth-card",
                h2 { "{tr(\"change_password\")}" }
                p { class: "muted", "{tr(\"login_required\")}" }
                button {
                    class: "btn btn-primary btn-block",
                    r#type: "button",
                    onclick: move |_| {
                        navigator.push(Route::Login {});
                    },
                    "{tr(\"login_button\")}"
                }
            }
        };
    };

    let submit_user = user.clone();
    let mut submit = move |_| {
        error.set(None);
        let user_for_change = submit_user.clone();
        let secret = password.read().clone();
        let confirmation = confirm.read().clone();
        spawn(async move {
            let result = tokio::task::spawn_blocking(move || {
                let services = services();
                auth::complete_forced_change(
                    &services.db,
                    services.hasher.as_ref(),
                    user_for_change.id,
                    &secret,
                    &confirmation,
                    &user_for_change.username,
                )
            })
            .await;
            match result {
                Ok(Ok(_)) => {
                    state.pending_user.set(None);
                    state.ok("password_changed");
                    navigator.push(Route::Login {});
                }
                Ok(Err(failure)) => error.set(Some(tr(&failure.key).to_string())),
                Err(_) => error.set(Some(tr("unexpected_error").to_string())),
            }
        });
    };

    rsx! {
        div { class: "auth-card",
            div { class: "auth-card-head",
                span { class: "eyebrow", "{tr(\"app_name\")}" }
                h2 { "{tr(\"must_change_password\")}" }
                p { class: "muted", "{tr(\"must_change_password_desc\")}" }
            }
            form {
                class: "stack",
                onsubmit: move |event| {
                    event.prevent_default();
                    submit(());
                },
                div { class: "user-strip",
                    div { class: "avatar", "{user.display_name.chars().next().unwrap_or('7')}" }
                    div {
                        strong { "{user.display_name}" }
                        span { class: "muted small", dir: "ltr", "@{user.username}" }
                    }
                }
                label { class: "field",
                    span { "{tr(\"new_password\")}" }
                    input {
                        r#type: "password",
                        dir: "ltr",
                        value: "{password}",
                        autocomplete: "new-password",
                        autofocus: true,
                        oninput: move |event| password.set(event.value()),
                    }
                }
                label { class: "field",
                    span { "{tr(\"confirm_new_password\")}" }
                    input {
                        r#type: "password",
                        dir: "ltr",
                        value: "{confirm}",
                        autocomplete: "new-password",
                        oninput: move |event| confirm.set(event.value()),
                    }
                }
                FieldError { message: error.read().clone() }
                button {
                    class: "btn btn-primary btn-block btn-lg",
                    r#type: "submit",
                    "{tr(\"save\")}"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppState;
    use crate::domain::settings::Settings;
    use crate::routes::Route;

    // AUD-01: while a one-time recovery code is shown, `has_users` must stay
    // false (SetupForm not unmounted); RecoveryCodeCard renders regardless.
    #[test]
    fn recovery_code_card_renders_one_time_code_with_continue() {
        fn harness() -> Element {
            use_context_provider(|| AppState::new_for_test(Settings::default(), false));
            rsx! {
                crate::views::auth::RecoveryCodeCard {
                    code: "TEST-CODE-1234".to_string(),
                    on_continue: move |_| {},
                }
            }
        }
        let mut dom = VirtualDom::new(harness);
        dom.rebuild_in_place();
        let html = dioxus_ssr::render(&dom);
        assert!(html.contains("TEST-CODE-1234"), "code rendered: {html}");
        // `on_continue` wiring is not leaked into markup.
        assert!(!html.contains("on_continue"));
    }

    // `auth_route_target` must not force `/setup` away while `has_users` is
    // still false (the recovery-code phase); it only routes once has_users=true.
    #[test]
    fn setup_not_redirected_while_recovery_code_pending() {
        assert_eq!(
            crate::views::shell::auth_route_target(&Route::Setup {}, false, false, false),
            None
        );
        assert_eq!(
            crate::views::shell::auth_route_target(&Route::Setup {}, true, false, false),
            Some(Route::Login {})
        );
    }
}
