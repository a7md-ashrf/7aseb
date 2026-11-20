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
