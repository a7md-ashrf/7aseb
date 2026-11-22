use std::collections::BTreeMap;

use crate::domain::sale::TaxConfig;

/// Typed application settings. Every field maps to a row in `settings`.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub language: String,
    pub currency_code: String,
    pub currency_symbol: String,
    pub return_window_days: i64,
    pub require_receipt_for_cashier_return: bool,
    pub allow_cashier_returns: bool,
    pub refund_admin_threshold_minor: i64,
    pub manager_override_enabled: bool,
    pub auto_lock_minutes: i64,
    pub cash_drawer_enabled: bool,
    pub tax_enabled: bool,
    pub tax_rate_bps: i64,
    pub tax_inclusive: bool,
    pub receipt_prefix: String,
    pub receipt_width_mm: i64,
    pub receipt_header: String,
    pub receipt_footer: String,
    pub return_policy_text: String,
    pub store_name: String,
    pub store_address: String,
    pub store_phone: String,
    pub tax_number: String,
    pub backup_dir: String,
    pub backup_retention: i64,
    pub auto_backup_daily: bool,
    pub receipt_print_automatically: bool,
    pub low_stock_visible_on_dashboard: bool,
    pub business_day_mode: String,
}

pub const DEFAULT_ROWS: &[(&str, &str)] = &[
    ("language", "ar"),
    ("currency_code", "EGP"),
    ("currency_symbol", "ج.م"),
    ("return_window_days", "3"),
    ("require_receipt_for_cashier_return", "1"),
    ("allow_cashier_returns", "1"),
    ("refund_admin_threshold_minor", "0"),
    ("manager_override_enabled", "1"),
    ("auto_lock_minutes", "5"),
    ("cash_drawer_enabled", "1"),
    ("tax_enabled", "0"),
    ("tax_rate_bps", "1400"),
    ("tax_inclusive", "1"),
    ("receipt_prefix", "INV"),
    ("receipt_width_mm", "80"),
    ("receipt_header", ""),
    ("receipt_footer", ""),
    ("return_policy_text", ""),
    ("store_name", "7aseb"),
    ("store_address", ""),
    ("store_phone", ""),
    ("tax_number", ""),
    ("backup_dir", ""),
    ("backup_retention", "14"),
    ("auto_backup_daily", "1"),
    ("receipt_print_automatically", "0"),
    ("low_stock_visible_on_dashboard", "1"),
    ("business_day_mode", "local_midnight"),
];

fn parse_bool(value: &str, default: bool) -> bool {
    match value {
        "1" | "true" => true,
        "0" | "false" => false,
        _ => default,
    }
}

fn parse_i64(value: &str, default: i64) -> i64 {
    value.trim().parse::<i64>().unwrap_or(default)
}

impl Default for Settings {
    fn default() -> Self {
        Self::from_map(&BTreeMap::new())
    }
}

impl Settings {
    pub fn from_map(map: &BTreeMap<String, String>) -> Self {
        let get = |key: &str| -> Option<&str> { map.get(key).map(|s| s.as_str()) };
        let value = |key: &str| -> String { get(key).unwrap_or_default().to_string() };
        let default = |key: &str| -> String {
            DEFAULT_ROWS
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
                .unwrap_or_default()
        };
        let with_default = |key: &str| -> String {
            match get(key) {
                Some(v) => v.to_string(),
                None => default(key),
            }
        };
        let int = |key: &str| -> i64 {
            let fallback = parse_i64(&default(key), 0);
            parse_i64(&with_default(key), fallback)
        };
        let boolean = |key: &str| -> bool {
            let fallback = parse_bool(&default(key), false);
            parse_bool(&with_default(key), fallback)
        };

        Self {
            language: with_default("language"),
            currency_code: with_default("currency_code"),
            currency_symbol: with_default("currency_symbol"),
            return_window_days: int("return_window_days").clamp(0, 3650),
            require_receipt_for_cashier_return: boolean("require_receipt_for_cashier_return"),
            allow_cashier_returns: boolean("allow_cashier_returns"),
            refund_admin_threshold_minor: int("refund_admin_threshold_minor").max(0),
            manager_override_enabled: boolean("manager_override_enabled"),
            auto_lock_minutes: int("auto_lock_minutes").clamp(0, 240),
            cash_drawer_enabled: boolean("cash_drawer_enabled"),
            tax_enabled: boolean("tax_enabled"),
            tax_rate_bps: int("tax_rate_bps").clamp(0, 10_000),
            tax_inclusive: boolean("tax_inclusive"),
            receipt_prefix: with_default("receipt_prefix"),
            receipt_width_mm: int("receipt_width_mm").clamp(58, 120),
            receipt_header: value("receipt_header"),
            receipt_footer: value("receipt_footer"),
            return_policy_text: value("return_policy_text"),
            store_name: with_default("store_name"),
            store_address: value("store_address"),
            store_phone: value("store_phone"),
            tax_number: value("tax_number"),
            backup_dir: value("backup_dir"),
            backup_retention: int("backup_retention").clamp(1, 365),
            auto_backup_daily: boolean("auto_backup_daily"),
            receipt_print_automatically: boolean("receipt_print_automatically"),
            low_stock_visible_on_dashboard: boolean("low_stock_visible_on_dashboard"),
            business_day_mode: with_default("business_day_mode"),
        }
    }

    pub fn tax_config(&self) -> TaxConfig {
        TaxConfig {
            enabled: self.tax_enabled,
            rate_bps: self.tax_rate_bps,
            inclusive: self.tax_inclusive,
        }
    }

    pub fn as_map(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        let mut put = |k: &str, v: String| {
            map.insert(k.to_string(), v);
        };
        put("language", self.language.clone());
        put("currency_code", self.currency_code.clone());
        put("currency_symbol", self.currency_symbol.clone());
        put("return_window_days", self.return_window_days.to_string());
        put(
            "require_receipt_for_cashier_return",
            bool_str(self.require_receipt_for_cashier_return),
        );
        put(
            "allow_cashier_returns",
            bool_str(self.allow_cashier_returns),
        );
        put(
            "refund_admin_threshold_minor",
            self.refund_admin_threshold_minor.to_string(),
        );
        put(
            "manager_override_enabled",
            bool_str(self.manager_override_enabled),
        );
        put("auto_lock_minutes", self.auto_lock_minutes.to_string());
        put("cash_drawer_enabled", bool_str(self.cash_drawer_enabled));
        put("tax_enabled", bool_str(self.tax_enabled));
        put("tax_rate_bps", self.tax_rate_bps.to_string());
        put("tax_inclusive", bool_str(self.tax_inclusive));
        put("receipt_prefix", self.receipt_prefix.clone());
        put("receipt_width_mm", self.receipt_width_mm.to_string());
        put("receipt_header", self.receipt_header.clone());
        put("receipt_footer", self.receipt_footer.clone());
        put("return_policy_text", self.return_policy_text.clone());
        put("store_name", self.store_name.clone());
        put("store_address", self.store_address.clone());
        put("store_phone", self.store_phone.clone());
        put("tax_number", self.tax_number.clone());
        put("backup_dir", self.backup_dir.clone());
        put("backup_retention", self.backup_retention.to_string());
        put("auto_backup_daily", bool_str(self.auto_backup_daily));
        put(
            "receipt_print_automatically",
            bool_str(self.receipt_print_automatically),
        );
        put(
            "low_stock_visible_on_dashboard",
            bool_str(self.low_stock_visible_on_dashboard),
        );
        put("business_day_mode", self.business_day_mode.clone());
        map
    }

    /// Return policy text for a receipt: the custom text when set, otherwise
    /// a localized default using the given (possibly snapshotted) window.
    pub fn return_policy_for(&self, window_days: i64, lang: crate::i18n::Language) -> String {
        if !self.return_policy_text.trim().is_empty() {
            return self.return_policy_text.trim().to_string();
        }
        match lang {
            crate::i18n::Language::Ar => format!(
                "يمكن الإرجاع خلال {} يوم من تاريخ الشراء بفاتورة أصلية.",
                window_days
            ),
            crate::i18n::Language::En => format!(
                "Returns accepted within {} days of purchase with the original receipt.",
                window_days
            ),
        }
    }
}

fn bool_str(value: bool) -> String {
    if value { "1" } else { "0" }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_typed() {
        let settings = Settings::default();
        assert_eq!(settings.language, "ar");
        assert_eq!(settings.return_window_days, 3);
        assert_eq!(settings.tax_rate_bps, 1400);
        assert!(!settings.tax_enabled);
        assert!(settings.tax_inclusive);
    }

    #[test]
    fn round_trips_through_map() {
        let settings = Settings {
            return_window_days: 7,
            tax_enabled: true,
            ..Settings::default()
        };
        let map = settings.as_map();
        let parsed = Settings::from_map(&map);
        assert_eq!(parsed.return_window_days, 7);
        assert!(parsed.tax_enabled);
    }
}
