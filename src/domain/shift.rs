use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shift {
    pub id: i64,
    pub user_id: i64,
    pub user_name: String,
    pub username: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub is_open: bool,
    pub opening_float_minor: i64,
    pub counted_cash_minor: Option<i64>,
    pub expected_cash_minor: Option<i64>,
    pub variance_minor: Option<i64>,
    pub close_note: Option<String>,
    pub end_reason: Option<String>,
    pub ended_by_user_id: Option<i64>,
    pub last_activity_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShiftSummary {
    pub shift: Shift,
    pub sales_count: i64,
    pub sales_gross_minor: i64,
    pub cash_sales_minor: i64,
    pub card_sales_minor: i64,
    pub refunds_count: i64,
    pub refunds_total_minor: i64,
    pub cash_refunds_minor: i64,
    pub expected_cash_minor: i64,
    pub counted_cash_minor: Option<i64>,
    pub variance_minor: Option<i64>,
}

impl ShiftSummary {
    pub fn cash_in_drawer_minor(&self) -> i64 {
        self.shift.opening_float_minor + self.cash_sales_minor - self.cash_refunds_minor
    }
}

pub const END_REASON_LOGOUT: &str = "logout";
pub const END_REASON_APP_CLOSED: &str = "app_closed";
pub const END_REASON_APP_RESTARTED: &str = "app_restarted";
pub const END_REASON_FORCED_ADMIN: &str = "forced_admin";
pub const END_REASON_PASSWORD_RESET: &str = "password_reset";
