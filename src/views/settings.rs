use dioxus::prelude::*;

use crate::app::AppState;
use crate::components::ui::{FieldError, PageHeader, SectionCard};
use crate::domain::settings::Settings;
use crate::i18n::Language;
use crate::services::{services, settings as settings_service};

#[derive(Clone, PartialEq)]
struct Draft {
    store_name: String,
    store_address: String,
    store_phone: String,
    tax_number: String,
    language: String,
    receipt_prefix: String,
    receipt_width: String,
    receipt_header: String,
    receipt_footer: String,
    receipt_print_automatically: bool,
    return_window_days: String,
    require_receipt: bool,
    allow_cashier_returns: bool,
    refund_threshold: String,
    manager_override: bool,
    return_policy_text: String,
    auto_lock_minutes: String,
    tax_enabled: bool,
    tax_rate: String,
    tax_inclusive: bool,
    cash_drawer_enabled: bool,
    backup_dir: String,
    backup_retention: String,
    auto_backup_daily: bool,
}

impl Draft {
    fn from_settings(settings: &Settings) -> Self {
        Self {
            store_name: settings.store_name.clone(),
            store_address: settings.store_address.clone(),
            store_phone: settings.store_phone.clone(),
            tax_number: settings.tax_number.clone(),
            language: settings.language.clone(),
            receipt_prefix: settings.receipt_prefix.clone(),
            receipt_width: settings.receipt_width_mm.to_string(),
            receipt_header: settings.receipt_header.clone(),
            receipt_footer: settings.receipt_footer.clone(),
            receipt_print_automatically: settings.receipt_print_automatically,
            return_window_days: settings.return_window_days.to_string(),
            require_receipt: settings.require_receipt_for_cashier_return,
            allow_cashier_returns: settings.allow_cashier_returns,
            refund_threshold: crate::domain::money::format_minor(
                settings.refund_admin_threshold_minor,
            ),
            manager_override: settings.manager_override_enabled,
            return_policy_text: settings.return_policy_text.clone(),
            auto_lock_minutes: settings.auto_lock_minutes.to_string(),
            tax_enabled: settings.tax_enabled,
            tax_rate: format!("{:.2}", settings.tax_rate_bps as f64 / 100.0),
            tax_inclusive: settings.tax_inclusive,
            cash_drawer_enabled: settings.cash_drawer_enabled,
            backup_dir: settings.backup_dir.clone(),
            backup_retention: settings.backup_retention.to_string(),
            auto_backup_daily: settings.auto_backup_daily,
        }
    }

    fn apply(&self, base: &Settings) -> Result<Settings, String> {
        let int = |value: &str, key: &str| -> Result<i64, String> {
            value.trim().parse::<i64>().map_err(|_| key.to_string())
        };
        let amount = |value: &str| -> Result<i64, String> {
            crate::domain::money::parse_amount(value)
                .map(|amount| amount.minor())
                .ok_or_else(|| "error.invalid_amount".to_string())
        };
        let mut next = base.clone();
        next.store_name = self.store_name.trim().to_string();
        next.store_address = self.store_address.trim().to_string();
        next.store_phone = self.store_phone.trim().to_string();
        next.tax_number = self.tax_number.trim().to_string();
        next.language = self.language.clone();
        next.receipt_prefix = self.receipt_prefix.trim().to_string();
        next.receipt_width_mm = int(&self.receipt_width, "error.receipt_width")?;
        next.receipt_header = self.receipt_header.trim().to_string();
        next.receipt_footer = self.receipt_footer.trim().to_string();
        next.receipt_print_automatically = self.receipt_print_automatically;
        next.return_window_days = int(&self.return_window_days, "error.return_window")?;
        next.require_receipt_for_cashier_return = self.require_receipt;
        next.allow_cashier_returns = self.allow_cashier_returns;
        next.refund_admin_threshold_minor = amount(&self.refund_threshold)?;
        next.manager_override_enabled = self.manager_override;
        next.return_policy_text = self.return_policy_text.trim().to_string();
        next.auto_lock_minutes = int(&self.auto_lock_minutes, "error.auto_lock")?;
        next.tax_enabled = self.tax_enabled;
        next.tax_rate_bps = amount(&self.tax_rate)?;
        next.tax_inclusive = self.tax_inclusive;
        next.cash_drawer_enabled = self.cash_drawer_enabled;
        next.backup_dir = self.backup_dir.trim().to_string();
        next.backup_retention = int(&self.backup_retention, "error.backup_retention")?;
        next.auto_backup_daily = self.auto_backup_daily;
        Ok(next)
    }
}

#[component]
pub fn SettingsPage() -> Element {
    let mut state = use_context::<AppState>();
    let lang = state.lang();
    let tr = move |key: &str| crate::i18n::t(lang, key);
    let settings_now = state.settings.read().clone();
    let mut draft = use_signal(|| Draft::from_settings(&settings_now));
    let mut error = use_signal(|| Option::<String>::None);
    let mut busy = use_signal(|| false);

    let mut save = move || {
        if *busy.read() {
            return;
        }
        let Some(actor) = state.actor() else {
            return;
        };
        error.set(None);
        let value = draft.read().clone();
        let next = match value.apply(&state.settings.read()) {
            Ok(next) => next,
            Err(key) => {
                error.set(Some(tr(&key).to_string()));
                return;
            }
        };
        busy.set(true);
        match settings_service::update(&actor, &services().db, &next) {
            Ok(saved) => {
                busy.set(false);
                state.settings.set(saved.clone());
                state.language.set(Language::from_code(&saved.language));
                state.ok("settings_saved");
            }
            Err(failure) => {
                busy.set(false);
                error.set(Some(tr(&failure.key).to_string()));
            }
        }
    };

    rsx! {
        div { class: "page-stack",
            PageHeader {
                title: tr("nav.settings").to_string(),
                subtitle: Some(tr("settings_hint").to_string()),
            }

            FieldError { message: error.read().clone() }

            div { class: "settings-grid",
                SectionCard {
                    title: tr("general").to_string(),
                    div { class: "form-grid",
                        label { class: "field",
                            span { "{tr(\"store_name\")}" }
                            input {
                                r#type: "text",
                                value: "{draft.read().store_name}",
                                oninput: move |event| draft.with_mut(|draft| draft.store_name = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"store_phone\")}" }
                            input {
                                r#type: "text",
                                dir: "ltr",
                                value: "{draft.read().store_phone}",
                                oninput: move |event| draft.with_mut(|draft| draft.store_phone = event.value()),
                            }
                        }
                        label { class: "field span-2",
                            span { "{tr(\"store_address\")}" }
                            input {
                                r#type: "text",
                                value: "{draft.read().store_address}",
                                oninput: move |event| draft.with_mut(|draft| draft.store_address = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"tax_number\")}" }
                            input {
                                r#type: "text",
                                dir: "ltr",
                                value: "{draft.read().tax_number}",
                                oninput: move |event| draft.with_mut(|draft| draft.tax_number = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"language\")}" }
                            select {
                                value: "{draft.read().language}",
                                onchange: move |event| draft.with_mut(|draft| draft.language = event.value()),
                                option { value: "ar", "العربية" }
                                option { value: "en", "English" }
                            }
                        }
                    }
                }

                SectionCard {
                    title: tr("receipt_settings").to_string(),
                    div { class: "form-grid",
                        label { class: "field",
                            span { "{tr(\"receipt_prefix\")}" }
                            input {
                                r#type: "text",
                                dir: "ltr",
                                value: "{draft.read().receipt_prefix}",
                                oninput: move |event| draft.with_mut(|draft| draft.receipt_prefix = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"receipt_width\")}" }
                            select {
                                value: "{draft.read().receipt_width}",
                                onchange: move |event| draft.with_mut(|draft| draft.receipt_width = event.value()),
                                option { value: "58", "58 mm" }
                                option { value: "80", "80 mm" }
                            }
                        }
                        label { class: "field span-2",
                            span { "{tr(\"receipt_header\")}" }
                            textarea {
                                rows: 2,
                                value: "{draft.read().receipt_header}",
                                oninput: move |event| draft.with_mut(|draft| draft.receipt_header = event.value()),
                            }
                        }
                        label { class: "field span-2",
                            span { "{tr(\"receipt_footer\")}" }
                            textarea {
                                rows: 2,
                                value: "{draft.read().receipt_footer}",
                                oninput: move |event| draft.with_mut(|draft| draft.receipt_footer = event.value()),
                            }
                        }
                        label { class: "check-row span-2",
                            input {
                                r#type: "checkbox",
                                checked: draft.read().receipt_print_automatically,
                                onchange: move |event| draft.with_mut(|draft| draft.receipt_print_automatically = event.checked()),
                            }
                            span { "{tr(\"receipt_print_automatically\")}" }
                        }
                    }
                }

                SectionCard {
                    title: tr("returns_settings").to_string(),
                    div { class: "form-grid",
                        label { class: "field",
                            span { "{tr(\"return_window_days\")}" }
                            input {
                                r#type: "number",
                                min: "0",
                                max: "3650",
                                dir: "ltr",
                                value: "{draft.read().return_window_days}",
                                oninput: move |event| draft.with_mut(|draft| draft.return_window_days = event.value()),
                            }
                        }
                        label { class: "field",
                            span { "{tr(\"refund_threshold\")}" }
                            input {
                                r#type: "text",
                                inputmode: "decimal",
                                dir: "ltr",
                                value: "{draft.read().refund_threshold}",
                                oninput: move |event| draft.with_mut(|draft| draft.refund_threshold = event.value()),
                            }
                            span { class: "hint", "{tr(\"refund_threshold_hint\")}" }
                        }
                        label { class: "check-row",
                            input {
                                r#type: "checkbox",
                                checked: draft.read().require_receipt,
                                onchange: move |event| draft.with_mut(|draft| draft.require_receipt = event.checked()),
                            }
                            span { "{tr(\"require_receipt\")}" }
                        }
                        label { class: "check-row",
                            input {
                                r#type: "checkbox",
                                checked: draft.read().allow_cashier_returns,
                                onchange: move |event| draft.with_mut(|draft| draft.allow_cashier_returns = event.checked()),
                            }
                            span { "{tr(\"allow_cashier_returns\")}" }
                        }
                        label { class: "check-row",
                            input {
                                r#type: "checkbox",
                                checked: draft.read().manager_override,
                                onchange: move |event| draft.with_mut(|draft| draft.manager_override = event.checked()),
                            }
                            span { "{tr(\"manager_override\")}" }
                        }
                        label { class: "field span-2",
                            span { "{tr(\"return_policy\")}" }
                            textarea {
                                rows: 2,
                                value: "{draft.read().return_policy_text}",
                                oninput: move |event| draft.with_mut(|draft| draft.return_policy_text = event.value()),
                            }
                        }
                    }
                }

                SectionCard {
                    title: tr("security").to_string(),
                    subtitle: Some(tr("security_hint").to_string()),
                    div { class: "form-grid",
                        label { class: "field",
                            span { "{tr(\"auto_lock_minutes\")}" }
                            input {
                                r#type: "number",
                                min: "0",
                                max: "240",
                                dir: "ltr",
                                value: "{draft.read().auto_lock_minutes}",
                                oninput: move |event| draft.with_mut(|draft| draft.auto_lock_minutes = event.value()),
                            }
                        }
                    }
                }

                SectionCard {
                    title: tr("tax_settings").to_string(),
                    div { class: "form-grid",
                        label { class: "check-row span-2",
                            input {
                                r#type: "checkbox",
                                checked: draft.read().tax_enabled,
                                onchange: move |event| draft.with_mut(|draft| draft.tax_enabled = event.checked()),
                            }
                            span { "{tr(\"tax_enabled\")}" }
                        }
                        label { class: "field",
                            span { "{tr(\"tax_rate\")} (%)" }
                            input {
                                r#type: "text",
                                inputmode: "decimal",
                                dir: "ltr",
                                value: "{draft.read().tax_rate}",
                                oninput: move |event| draft.with_mut(|draft| draft.tax_rate = event.value()),
                            }
                        }
                        label { class: "check-row",
                            input {
                                r#type: "checkbox",
                                checked: draft.read().tax_inclusive,
                                onchange: move |event| draft.with_mut(|draft| draft.tax_inclusive = event.checked()),
                            }
                            span { "{tr(\"tax_inclusive\")}" }
                        }
                    }
                }

                SectionCard {
                    title: tr("cash_drawer").to_string(),
                    label { class: "check-row",
                        input {
                            r#type: "checkbox",
                            checked: draft.read().cash_drawer_enabled,
                            onchange: move |event| draft.with_mut(|draft| draft.cash_drawer_enabled = event.checked()),
                        }
                        span { "{tr(\"cash_drawer\")}" }
                    }
                    p { class: "muted small", "{tr(\"shift_open_hint\")}" }
                }

                SectionCard {
                    title: tr("backups").to_string(),
                    div { class: "form-grid",
                        label { class: "field span-2",
                            span { "{tr(\"backup_dir\")}" }
                            input {
                                r#type: "text",
                                dir: "ltr",
                                value: "{draft.read().backup_dir}",
                                oninput: move |event| draft.with_mut(|draft| draft.backup_dir = event.value()),
                            }
                            span { class: "hint", "{tr(\"backup_dir_warning\")}" }
                        }
                        label { class: "field",
                            span { "{tr(\"backup_retention\")}" }
                            input {
                                r#type: "number",
                                min: "1",
                                max: "365",
                                dir: "ltr",
                                value: "{draft.read().backup_retention}",
                                oninput: move |event| draft.with_mut(|draft| draft.backup_retention = event.value()),
                            }
                        }
                        label { class: "check-row",
                            input {
                                r#type: "checkbox",
                                checked: draft.read().auto_backup_daily,
                                onchange: move |event| draft.with_mut(|draft| draft.auto_backup_daily = event.checked()),
                            }
                            span { "{tr(\"auto_backup_daily\")}" }
                        }
                    }
                }
            }

            div { class: "form-actions sticky",
                button {
                    class: "btn btn-primary btn-lg",
                    r#type: "button",
                    disabled: *busy.read(),
                    onclick: move |_| save(),
                    if *busy.read() { "{tr(\"loading\")}" } else { "{tr(\"save\")}" }
                }
            }
        }
    }
}
