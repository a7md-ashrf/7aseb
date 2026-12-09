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
    pub disposition: ReturnDisposition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReturnSettlementKind {
    DebtReduction,
    Cash,
    Card,
}

impl ReturnSettlementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DebtReduction => "debt_reduction",
            Self::Cash => "cash",
            Self::Card => "card",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "debt_reduction" => Some(Self::DebtReduction),
            "cash" => Some(Self::Cash),
            "card" => Some(Self::Card),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnSettlement {
    pub id: i64,
    pub return_id: i64,
    pub kind: ReturnSettlementKind,
    pub amount_minor: i64,
    pub debt_ledger_entry_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnDetail {
    pub ret: Return,
    pub items: Vec<ReturnItem>,
    pub settlements: Vec<ReturnSettlement>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReturnDisposition {
    Sellable,
    Damaged,
    WriteOff,
}

impl ReturnDisposition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sellable => "sellable",
            Self::Damaged => "damaged",
            Self::WriteOff => "write_off",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sellable" => Some(Self::Sellable),
            "damaged" => Some(Self::Damaged),
            "write_off" => Some(Self::WriteOff),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReturnSelection {
    pub sale_item_id: i64,
    pub quantity: i64,
    pub disposition: ReturnDisposition,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReturnRequest {
    pub sale_id: i64,
    pub items: Vec<ReturnSelection>,
    pub reason: String,
    pub note: Option<String>,
    pub receiptless: bool,
    /// Actual monetary refund tender for the already-paid excess of credit sales.
    pub monetary_refund_method: Option<PaymentMethod>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReturnEligibility {
    pub sale_id: i64,
    pub receipt_no: String,
    pub deadline_at: Option<i64>,
    pub is_late: bool,
    pub is_receiptless: bool,
    pub can_process: bool,
    pub denial_key: Option<String>,
    pub lines: Vec<ReturnableLine>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReturnableLine {
    pub sale_item_id: i64,
    pub product_id: i64,
    pub name: String,
    pub sold_quantity: i64,
    pub remaining_quantity: i64,
    pub final_amount_minor: i64,
    pub remaining_amount_minor: i64,
    /// Refund for taking the full remaining quantity.
    pub max_refund_minor: i64,
    /// False after the original product was hard-deleted.
    pub product_available: bool,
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
        assert_eq!(calculate_refund(1000, 3, 1), 300);
        assert_eq!(calculate_refund(1000, 3, 2), 700);
        assert_eq!(calculate_refund(1000, 3, 3), 1000);
        assert_eq!(calculate_refund(100, 3, 3), 100);
        assert_eq!(calculate_refund(100, 3, 4), 100);
        assert_eq!(calculate_refund(100, 0, 1), 0);
    }
}
