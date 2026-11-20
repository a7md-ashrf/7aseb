use serde::{Deserialize, Serialize};

use crate::domain::sale::PaymentMethod;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Return {
    pub id: i64,
    pub return_no: String,
    pub sale_id: i64,
    pub sale_receipt_no: String,
    pub shift_id: i64,
    pub processed_by: i64,
    pub processed_by_name: String,
    pub approved_by: Option<i64>,
    pub approved_by_name: Option<String>,
    pub approval_reason: Option<String>,
    pub reason: String,
    pub total_minor: i64,
    pub payment_method: PaymentMethod,
    pub note: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnItem {
    pub id: i64,
    pub return_id: i64,
    pub sale_item_id: i64,
    pub product_id: i64,
    pub product_name: String,
    pub quantity: i64,
    pub refund_amount_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnDetail {
    pub ret: Return,
    pub items: Vec<ReturnItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReturnRequest {
    pub sale_id: i64,
    /// Receipt number used to look up the sale. Required for cashier returns.
    pub receipt_no: Option<String>,
    /// (sale_item_id, quantity)
    pub items: Vec<(i64, i64)>,
    pub reason: String,
    pub note: Option<String>,
    pub receiptless: bool,
    pub approval: Option<ManagerCredentials>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ManagerCredentials {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReturnEligibility {
    pub sale_id: i64,
    pub receipt_no: String,
    pub deadline_at: Option<i64>,
    pub is_late: bool,
    pub is_receiptless: bool,
    pub requires_approval: bool,
    pub approval_reason: Option<String>,
    pub lines: Vec<ReturnableLine>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReturnableLine {
    pub sale_item_id: i64,
    pub product_id: i64,
    pub name: String,
    pub unit: String,
    pub sold_quantity: i64,
    pub remaining_quantity: i64,
    pub final_amount_minor: i64,
    pub remaining_amount_minor: i64,
    /// Refund for taking the full remaining quantity.
    pub max_refund_minor: i64,
}

/// Refund for a quantity given the remaining quantity and remaining paid amount.
pub fn calculate_refund(remaining_amount_minor: i64, remaining_qty: i64, take_qty: i64) -> i64 {
    crate::domain::money::proportional_amount(remaining_amount_minor, remaining_qty, take_qty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refund_never_exceeds_remaining() {
        assert_eq!(calculate_refund(1000, 3, 1), 333);
        assert_eq!(calculate_refund(1000, 3, 2), 667);
        assert_eq!(calculate_refund(1000, 3, 3), 1000);
        assert_eq!(calculate_refund(100, 3, 3), 100);
        assert_eq!(calculate_refund(100, 3, 4), 100);
        assert_eq!(calculate_refund(100, 0, 1), 0);
    }
}
