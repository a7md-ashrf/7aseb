use std::fmt;

/// A user-facing error with a stable i18n key and optional technical detail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppError {
    pub key: String,
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            detail: None,
        }
    }

    pub fn with_detail(key: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            detail: Some(detail.into()),
        }
    }

    /// Technical detail for logs, never shown as the primary message.
    pub fn log_detail(&self) -> String {
        match &self.detail {
            Some(detail) => format!("{} ({detail})", self.key),
            None => self.key.clone(),
        }
    }
}

pub fn err_detail(key: impl Into<String>, detail: impl Into<String>) -> AppError {
    AppError::with_detail(key, detail)
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(detail) if !detail.is_empty() => write!(f, "{}: {detail}", self.key),
            _ => write!(f, "{}", self.key),
        }
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(value: rusqlite::Error) -> Self {
        let detail = value.to_string();
        if detail.contains("UNIQUE constraint failed: users.username") {
            return AppError::with_detail("error.username_taken", detail);
        }
        if detail.contains("UNIQUE constraint failed: products.sku") {
            return AppError::with_detail("error.sku_taken", detail);
        }
        if detail.contains("UNIQUE constraint failed: products.barcode") {
            return AppError::with_detail("error.barcode_taken", detail);
        }
        if detail.contains("UNIQUE constraint failed: categories.name") {
            return AppError::with_detail("error.category_exists", detail);
        }
        // Trigger-aborted category duplicate (0005 duplicate triggers).
        if detail.contains("category exists") {
            return AppError::with_detail("error.category_exists", detail);
        }
        // Map schema trigger aborts to stable keys (AUD-12 / 0005 / 0006).
        for (needle, key) in [
            ("last admin", "error.last_admin"),
            ("stock key exhausted", "error.stock_key_used"),
            ("sale product missing", "error.product_missing"),
            ("stock product missing", "error.product_missing"),
            ("invalid shift bounds", "error.shift_invalid"),
            ("product delete forbidden", "error.product_delete_forbidden"),
            (
                "category delete forbidden",
                "error.category_delete_forbidden",
            ),
            (
                "product name must not be empty",
                "error.product_name_required",
            ),
            ("refunds must not decrease", "error.refunds_nondecreasing"),
            ("refund exceeds sale line", "error.refund_exceeds"),
            ("return exceeds remaining sale line", "error.return_exceeds"),
            ("invalid receipt sequence", "error.invalid_receipt_sequence"),
            (
                "sku and barcode must not be empty",
                "error.sku_barcode_required",
            ),
        ] {
            if detail.contains(needle) {
                return AppError::with_detail(key, detail);
            }
        }
        // SQLite raises "integer overflow" for SUM/integer arithmetic overflow;
        // surface it as a numeric-overflow error, not generic `error.database`.
        if detail.contains("integer overflow") {
            return AppError::with_detail("error.numeric_overflow", detail);
        }
        AppError::with_detail("error.database", detail)
    }
}

impl From<argon2::password_hash::Error> for AppError {
    fn from(value: argon2::password_hash::Error) -> Self {
        AppError::with_detail("error.password_hash", value.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        AppError::with_detail("error.io", value.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
