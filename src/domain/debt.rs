use serde::{Deserialize, Serialize};

use crate::domain::sale::PaymentMethod;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DebtStatus {
    Open,
    Partial,
    Settled,
}

impl DebtStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Partial => "partial",
            Self::Settled => "settled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "open" => Some(Self::Open),
            "partial" => Some(Self::Partial),
            "settled" => Some(Self::Settled),
            _ => None,
        }
    }

    pub fn for_balance(principal_minor: i64, outstanding_minor: i64) -> Self {
        if outstanding_minor == 0 {
            Self::Settled
        } else if outstanding_minor == principal_minor {
            Self::Open
        } else {
            Self::Partial
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DebtCustomer {
    pub id: i64,
    pub linked_user_id: Option<i64>,
    pub name: String,
    pub normalized_name: String,
    pub note: Option<String>,
    pub merged_into_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DebtSummary {
    pub id: i64,
    pub sale_id: i64,
    pub customer_id: i64,
    pub customer_name: String,
    pub principal_minor: i64,
    pub initial_payment_minor: i64,
    pub initial_outstanding_minor: i64,
    pub outstanding_minor: i64,
    pub status: DebtStatus,
    pub created_by: i64,
    pub shift_id: i64,
    pub created_at: i64,
    pub due_at: Option<i64>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebtEntryType {
    Charge,
    Payment,
    ReturnReduction,
}

impl DebtEntryType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Charge => "charge",
            Self::Payment => "payment",
            Self::ReturnReduction => "return_reduction",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "charge" => Some(Self::Charge),
            "payment" => Some(Self::Payment),
            "return_reduction" => Some(Self::ReturnReduction),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DebtLedgerEntry {
    pub id: i64,
    pub debt_id: i64,
    pub entry_type: DebtEntryType,
    pub amount_minor: i64,
    pub balance_after_minor: i64,
    pub payment_method: Option<PaymentMethod>,
    pub cash_received_minor: Option<i64>,
    pub change_minor: Option<i64>,
    pub return_id: Option<i64>,
    pub actor_id: i64,
    pub shift_id: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DebtDetail {
    pub debt: DebtSummary,
    pub entries: Vec<DebtLedgerEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct DebtFilter {
    pub customer_id: Option<i64>,
    pub created_by: Option<i64>,
    pub status: Option<DebtStatus>,
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub limit: i64,
}
