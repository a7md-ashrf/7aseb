use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{
    Badge, ConfirmDialog, EmptyState, FieldError, Icon, Modal, PageHeader, Spinner,
};
use crate::domain::product::Category;
use crate::services::{catalog, services};

#[component]
pub fn CategoriesPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let is_admin = state.is_admin();

    let mut refresh = use_signal(|| 0u32);
    let mut show_new = use_signal(|| false);
    let mut new_name = use_signal(String::new);
    let mut rename_target = use_signal(|| Option::<Category>::None);
    let mut rename_value = use_signal(String::new);
    let mut toggle_target = use_signal(|| Option::<Category>::None);
    let mut delete_target = use_signal(|| Option::<Category>::None);
    let mut delete_password = use_signal(String::new);
    let mut delete_error = use_signal(|| Option::<String>::None);
    let mut error = use_signal(|| Option::<String>::None);
    let mut modal_error = use_signal(|| Option::<String>::None);
    let mut busy = use_signal(|| false);

    let mut categories = use_resource(move || {
        let _ = refresh();
        async move {
            let db = services().db.clone();
            tokio::task::spawn_blocking(move || catalog::list_categories(&db, true))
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
        let name_value = new_name.read().clone();
        match catalog::create_category(&actor, &services().db, &name_value) {
            Ok(_) => {
                busy.set(false);
                show_new.set(false);
                new_name.set(String::new());
                modal_error.set(None);
                state.ok("category_saved");
                refresh += 1;
                categories.restart();
            }
            Err(failure) => {
                busy.set(false);
                modal_error.set(Some(tr(&failure.key).to_string()));
            }
        }
    };

    let mut rename = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(target) = rename_target.read().clone() else {
            return;
        };
        match catalog::rename_category(&actor, &services().db, target.id, &rename_value.read()) {
            Ok(()) => {
                rename_target.set(None);
                modal_error.set(None);
                state.ok("category_saved");
                refresh += 1;
                categories.restart();
            }
            Err(failure) => modal_error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let mut toggle_active = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(target) = toggle_target.read().clone() else {
            return;
        };
        match catalog::set_category_active(&actor, &services().db, target.id, !target.is_active) {
            Ok(()) => {
                toggle_target.set(None);
                error.set(None);
                if target.is_active {
                    state.ok("category_deactivated");
                } else {
                    state.ok("category_activated");
                }
                refresh += 1;
                categories.restart();
            }
            Err(failure) => {
                toggle_target.set(None);
                error.set(Some(tr(&failure.key).to_string()));
            }
        }
    };

    let mut delete_category = move || {
        let Some(actor) = state.actor() else {
            return;
        };
        let Some(target) = delete_target.read().clone() else {
            return;
        };
        let password = delete_password.read().clone();
        match catalog::delete_category(
            &actor,
            &services().db,
            services().hasher.as_ref(),
            &password,
            target.id,
            "Deleted by administrator",
        ) {
            Ok(_) => {
                delete_target.set(None);
                delete_password.set(String::new());
                delete_error.set(None);
                state.ok("category_deleted");
                refresh += 1;
                categories.restart();
            }
            Err(failure) => delete_error.set(Some(tr(&failure.key).to_string())),
        }
    };

    let rename_target_value = rename_target.read().clone();
    let toggle_target_value = toggle_target.read().clone();
    let delete_target_value = delete_target.read().clone();
    let header_actions = if is_admin {
        rsx! {
            button {
                class: "btn btn-primary",
                r#type: "button",
                onclick: move |_| {
                    new_name.set(String::new());
                    modal_error.set(None);
                    show_new.set(true);
                },
                "{tr(\"new_category\")}"
            }
        }
    } else {
        rsx! {}
    };
    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("nav.categories").to_string(),
                subtitle: Some(tr("category_name").to_string()),
                actions: header_actions,
            }

            FieldError { message: error.read().clone() }

            match categories() {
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
                            EmptyState {
                                title: tr("no_data").to_string(),
                                hint: Some(tr("new_category").to_string()),
                                icon: Some("tags".to_string()),
                            }
                        }
                    } else {
                        rsx! {
                            div { class: "category-grid",
                                for category in list.iter().cloned() {
                                    {
                                        let rename_item = category.clone();
                                        let toggle_item = category.clone();
                                        rsx! {
                                            div {
                                                key: "{category.id}",
                                                class: if category.is_active { "category-card" } else { "category-card inactive" },
                                                div { class: "category-card-head",
                                                    span { class: "category-bubble", "{category.name.chars().next().unwrap_or('7')}" }
                                                    div { class: "grow",
                                                        strong { "{category.name}" }
                                                        div { class: "muted small", "{category.product_count} {tr(\"products_in_category\")}" }
                                                    }
                                                    if category.is_active {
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
                                                if is_admin {
                                                    div { class: "category-card-foot",
                                                        button {
                                                            class: "btn btn-ghost btn-sm",
                                                            r#type: "button",
                                                            onclick: move |_| {
                                                                rename_value.set(rename_item.name.clone());
                                                                rename_target.set(Some(rename_item.clone()));
                                                                modal_error.set(None);
                                                            },
                                                            Icon { name: "pencil", size: 14 }
                                                            "{tr(\"rename\")}"
                                                        }
                                                        button {
                                                            class: if toggle_item.is_active { "btn btn-ghost btn-sm danger-text" } else { "btn btn-ghost btn-sm" },
                                                            r#type: "button",
                                                            onclick: move |_| toggle_target.set(Some(toggle_item.clone())),
                                                            if toggle_item.is_active {
                                                                "{tr(\"deactivate\")}"
                                                            } else {
                                                                "{tr(\"activate\")}"
                                                            }
                                                        }
                                                        button {
                                                            class: "btn btn-ghost btn-sm danger-text",
                                                            r#type: "button",
                                                            onclick: {
                                                                let target = category.clone();
                                                                move |_| {
                                                                    delete_password.set(String::new());
                                                                    delete_error.set(None);
                                                                    delete_target.set(Some(target.clone()));
                                                                }
                                                            },
                                                            "{tr(\"delete\")}"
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

        if *show_new.read() {
            Modal {
                title: tr("new_category").to_string(),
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
                        "{tr(\"save\")}"
                    }
                },
                label { class: "field",
                    span { "{tr(\"category_name\")}" }
                    input {
                        r#type: "text",
                        value: "{new_name}",
                        autofocus: true,
                        oninput: move |event| new_name.set(event.value()),
                        onkeydown: move |event: KeyboardEvent| {
                            if event.key() == Key::Enter {
                                event.prevent_default();
                                create();
                            }
                        },
                    }
                }
                FieldError { message: modal_error.read().clone() }
            }
        }

        if let Some(target) = rename_target_value {
            Modal {
                title: tr("rename").to_string(),
                on_close: move |_| rename_target.set(None),
                footer: rsx! {
                    button {
                        class: "btn btn-ghost",
                        r#type: "button",
                        onclick: move |_| rename_target.set(None),
                        "{tr(\"cancel\")}"
                    }
                    button { class: "btn btn-primary", r#type: "button", onclick: move |_| rename(),
                        "{tr(\"save_changes\")}"
                    }
                },
                label { class: "field",
                    span { "{tr(\"category_name\")}" }
                    input {
                        r#type: "text",
                        value: "{rename_value}",
                        oninput: move |event| rename_value.set(event.value()),
                    }
                }
                FieldError { message: modal_error.read().clone() }
                p { class: "muted small", "{target.product_count} {tr(\"products_in_category\")}" }
            }
        }

        if let Some(target) = toggle_target_value {
            {
                let message = if target.is_active && target.product_count > 0 {
                    tr("confirm_category_deactivate").to_string()
                } else {
                    tr("are_you_sure").to_string()
                };
                rsx! {
                    ConfirmDialog {
                        title: if target.is_active { tr("deactivate").to_string() } else { tr("activate").to_string() },
                        message,
                        confirm_label: if target.is_active { tr("deactivate").to_string() } else { tr("activate").to_string() },
                        danger: target.is_active,
                        on_confirm: move |_| toggle_active(),
                        on_cancel: move |_| toggle_target.set(None),
                    }
                }
            }
        }

        if let Some(target) = delete_target_value {
            Modal {
                title: tr("delete_category").to_string(),
                on_close: move |_| delete_target.set(None),
                div { class: "stack",
                    div { class: "callout danger",
                        p { "{tr(\"delete_category_warning\")}" }
                        p {
                            strong { "{target.total_product_count}" }
                            " {tr(\"products_in_category\")}"
                        }
                    }
                    label { class: "field",
                        span { "{tr(\"current_password\")}" }
                        input {
                            r#type: "password",
                            value: "{delete_password}",
                            oninput: move |event| delete_password.set(event.value()),
                        }
                    }
                    FieldError { message: delete_error.read().clone() }
                    div { class: "row end gap-sm",
                        button {
                            class: "btn btn-secondary",
                            r#type: "button",
                            onclick: move |_| delete_target.set(None),
                            "{tr(\"cancel\")}"
                        }
                        button {
                            class: "btn btn-danger",
                            r#type: "button",
                            onclick: move |_| delete_category(),
                            "{tr(\"delete\")}"
                        }
                    }
                }
            }
        }
    }
}
