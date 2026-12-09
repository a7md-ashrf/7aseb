use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{FieldError, PageHeader, SectionCard};
use crate::domain::user::Role;
use crate::services::{services, users};

#[component]
pub fn RoleReviewPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let initial = use_hook(|| {
        state
            .actor()
            .and_then(|actor| users::list(&actor, &services().db).ok())
            .unwrap_or_default()
    });
    let initial_for_roles = initial.clone();
    let mut assignments = use_signal(|| {
        initial_for_roles
            .iter()
            .map(|user| (user.id, user.role))
            .collect::<Vec<_>>()
    });
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| Option::<String>::None);

    let save = move |_| {
        if *busy.read() {
            return;
        }
        let Some(actor) = state.actor() else {
            return;
        };
        busy.set(true);
        match users::review_roles(&actor, &services().db, &assignments.read()) {
            Ok(()) => {
                state.role_review_pending.set(false);
                error.set(None);
            }
            Err(failure) => error.set(Some(tr(&failure.key))),
        }
        busy.set(false);
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("role_review_title"),
                subtitle: Some(tr("role_review_confirm")),
            }
            SectionCard {
                title: tr("role_review_title"),
                for (index, user) in initial.iter().enumerate() {
                    div { class: "form-grid", key: "{user.id}",
                        div {
                            strong { "{user.display_name}" }
                            div { class: "muted small", dir: "ltr", "@{user.username}" }
                        }
                        select {
                            value: assignments.read()[index].1.as_str(),
                            onchange: move |event| {
                                if let Some(role) = Role::parse(&event.value()) {
                                    assignments.with_mut(|items| items[index].1 = role);
                                }
                            },
                            option { value: "admin", "{tr(\"role.admin\")}" }
                            option { value: "cashier", "{tr(\"role.cashier\")}" }
                        }
                    }
                }
                FieldError { message: error.read().clone() }
                button {
                    class: "btn btn-primary",
                    r#type: "button",
                    disabled: *busy.read(),
                    onclick: save,
                    "{tr(\"role_review_confirm\")}"
                }
            }
        }
    }
}
