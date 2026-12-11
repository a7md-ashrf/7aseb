use dioxus::prelude::*;

use crate::app::AppState;
pub use crate::components::icon::Icon;
use crate::domain::money::format_minor;
use crate::i18n::Language;

#[component]
pub fn PageHeader(
    title: String,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] actions: Option<Element>,
) -> Element {
    rsx! {
        header { class: "page-header",
            div { class: "page-header-text",
                h1 { "{title}" }
                if let Some(subtitle) = subtitle {
                    p { class: "muted", "{subtitle}" }
                }
            }
            if let Some(actions) = actions {
                div { class: "page-header-actions", {actions} }
            }
        }
    }
}

#[component]
pub fn Card(children: Element, #[props(default)] class: String) -> Element {
    rsx! {
        section { class: "card {class}", {children} }
    }
}

#[component]
pub fn SectionCard(
    title: String,
    #[props(default)] subtitle: Option<String>,
    #[props(default)] actions: Option<Element>,
    children: Element,
) -> Element {
    rsx! {
        section { class: "card section-card",
            div { class: "section-card-head",
                div {
                    h2 { "{title}" }
                    if let Some(subtitle) = subtitle {
                        p { class: "muted small", "{subtitle}" }
                    }
                }
                if let Some(actions) = actions {
                    div { class: "row gap-sm", {actions} }
                }
            }
            div { class: "section-card-body", {children} }
        }
    }
}

#[component]
pub fn StatCard(
    label: String,
    value: String,
    #[props(default)] hint: Option<String>,
    #[props(default)] tone: Option<String>,
    #[props(default)] icon: Option<String>,
) -> Element {
    let tone_class = tone.unwrap_or_default();
    rsx! {
        div { class: "stat-card {tone_class}",
            div { class: "stat-card-top",
                span { class: "stat-label", "{label}" }
                if let Some(icon) = icon {
                    span { class: "stat-icon",
                        Icon { name: icon, size: 16 }
                    }
                }
            }
            div { class: "stat-value", dir: "ltr", "{value}" }
            if let Some(hint) = hint {
                div { class: "stat-hint", "{hint}" }
            }
        }
    }
}

#[component]
pub fn Badge(label: String, #[props(default)] tone: Option<String>) -> Element {
    let class = format!("badge {}", tone.unwrap_or_else(|| "neutral".to_string()));
    rsx! {
        span { class, "{label}" }
    }
}

#[component]
pub fn MoneyText(minor: i64, #[props(default)] symbol: Option<String>) -> Element {
    rsx! {
        span { class: "money",
            span { class: "money-amount", dir: "ltr", {format_minor(minor)} }
            if let Some(symbol) = symbol {
                span { class: "money-symbol", "{symbol}" }
            }
        }
    }
}

#[component]
pub fn EmptyState(
    title: String,
    #[props(default)] hint: Option<String>,
    #[props(default)] icon: Option<String>,
) -> Element {
    let icon_name = icon.unwrap_or_else(|| "inbox".to_string());
    rsx! {
        div { class: "empty-state",
            div { class: "empty-icon",
                Icon { name: icon_name, size: 24 }
            }
            h3 { "{title}" }
            if let Some(hint) = hint {
                p { class: "muted", "{hint}" }
            }
        }
    }
}

#[component]
pub fn Spinner(#[props(default)] label: Option<String>) -> Element {
    rsx! {
        div { class: "spinner-wrap",
            span { class: "spinner", aria_hidden: "true" }
            if let Some(label) = label {
                span { class: "muted", "{label}" }
            }
        }
    }
}

#[component]
pub fn Modal(
    title: String,
    on_close: EventHandler<()>,
    #[props(default)] wide: bool,
    #[props(default)] footer: Option<Element>,
    children: Element,
) -> Element {
    let class = if wide { "modal wide" } else { "modal" };
    rsx! {
        div {
            class: "modal-backdrop",
            role: "presentation",
            onclick: move |_| on_close.call(()),
            div {
                class,
                role: "dialog",
                aria_modal: "true",
                aria_label: "{title}",
                onclick: move |event| event.stop_propagation(),
                div { class: "modal-head",
                    h2 { "{title}" }
                    button {
                        class: "icon-btn",
                        r#type: "button",
                        aria_label: "close",
                        onclick: move |_| on_close.call(()),
                        Icon { name: "x", size: 18 }
                    }
                }
                div { class: "modal-body", {children} }
                if let Some(footer) = footer {
                    div { class: "modal-footer", {footer} }
                }
            }
        }
    }
}

#[component]
pub fn ConfirmDialog(
    title: String,
    message: String,
    confirm_label: String,
    #[props(default)] danger: bool,
    on_confirm: EventHandler<()>,
    on_cancel: EventHandler<()>,
) -> Element {
    let state = use_context::<AppState>();
    let cancel_label = state.tr("cancel");
    rsx! {
        Modal {
            title,
            on_close: move |_| on_cancel.call(()),
            footer: rsx! {
                button {
                    class: "btn btn-ghost",
                    r#type: "button",
                    onclick: move |_| on_cancel.call(()),
                    "{cancel_label}"
                }
                button {
                    class: if danger { "btn btn-danger" } else { "btn btn-primary" },
                    r#type: "button",
                    onclick: move |_| on_confirm.call(()),
                    "{confirm_label}"
                }
            },
            p { "{message}" }
        }
    }
}

#[component]
pub fn LanguageToggle(#[props(default)] compact: bool) -> Element {
    let mut state = use_context::<AppState>();
    let current = state.lang();
    let class = if compact {
        "lang-toggle compact"
    } else {
        "lang-toggle"
    };
    rsx! {
        div { class, role: "group", aria_label: "language",
            button {
                class: if current == Language::Ar { "active" } else { "" },
                r#type: "button",
                onclick: move |_| state.set_language(Language::Ar),
                "العربية"
            }
            button {
                class: if current == Language::En { "active" } else { "" },
                r#type: "button",
                onclick: move |_| state.set_language(Language::En),
                "English"
            }
        }
    }
}

#[component]
pub fn FieldError(#[props(default)] message: Option<String>) -> Element {
    match message {
        Some(message) if !message.is_empty() => rsx! {
            p { class: "field-error", role: "alert", "{message}" }
        },
        _ => rsx! {},
    }
}

/// How long a toast stays visible before auto-dismissing (milliseconds).
pub const TOAST_TTL_MS: u64 = 4_000;

pub const GITHUB_PROFILE_URL: &str = "https://www.github.com/a7md-ashrf/a7mdashrf.io";
pub const GITHUB_PROFILE_LABEL: &str = "www.github.com/a7md-ashrf/a7mdashrf.io";

#[component]
pub fn PosWatermark() -> Element {
    rsx! {
        a {
            class: "pos-watermark",
            href: GITHUB_PROFILE_URL,
            target: "_blank",
            rel: "noopener noreferrer",
            dir: "ltr",
            {GITHUB_PROFILE_LABEL}
        }
    }
}

#[component]
pub fn ToastHost() -> Element {
    let mut state = use_context::<AppState>();

    // Auto-dismiss: a timer starts whenever a new toast appears and restarts
    // whenever the toast changes. Identity is the monotonic id, not the
    // content, so two identical consecutive toasts each get their full TTL.
    use_effect(move || {
        let Some(current) = state.toast.read().clone() else {
            return;
        };
        let id = current.id;
        spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(TOAST_TTL_MS)).await;
            let still_current = state.toast.read().as_ref().map(|toast| toast.id) == Some(id);
            if still_current {
                state.toast.set(None);
            }
        });
    });

    let toast = state.toast.read().clone();
    let lang = state.lang();
    let Some(toast) = toast else {
        return rsx! {};
    };
    let tone = match toast.kind {
        crate::app::ToastKind::Success => "success",
        crate::app::ToastKind::Error => "error",
    };
    let message = crate::i18n::t(lang, &toast.key);
    rsx! {
        div { class: "toast-host", aria_live: "polite",
            div { class: "toast {tone}",
                span { class: "toast-dot" }
                div { class: "toast-text",
                    strong { "{message}" }
                    if let Some(detail) = toast.detail {
                        span { class: "toast-detail", "{detail}" }
                    }
                }
                button {
                    class: "icon-btn",
                    r#type: "button",
                    aria_label: "dismiss",
                    onclick: move |_| state.toast.set(None),
                    Icon { name: "x", size: 16 }
                }
            }
        }
    }
}
