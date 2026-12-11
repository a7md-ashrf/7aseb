use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TreasuryMethod {
    Cash,
    Card,
    Bank,
    Wallet,
}

impl TreasuryMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Card => "card",
            Self::Bank => "bank",
            Self::Wallet => "wallet",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "cash" => Some(Self::Cash),
            "card" => Some(Self::Card),
            "bank" => Some(Self::Bank),
            "wallet" => Some(Self::Wallet),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Card => "card",
            Self::Bank => "bank",
            Self::Wallet => "wallet",
        }
    }

    pub const ALL: [Self; 4] = [Self::Cash, Self::Card, Self::Bank, Self::Wallet];
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TreasurySummary {
    pub cash_minor: i64,
    pub card_minor: i64,
    pub bank_minor: i64,
    pub wallet_minor: i64,
}

impl TreasurySummary {
    pub fn total_minor(&self) -> i64 {
        let mut total = 0i64;
        for value in [
            self.cash_minor,
            self.card_minor,
            self.bank_minor,
            self.wallet_minor,
        ] {
            total = total.saturating_add(value);
        }
        total
    }

    pub fn balance(&self, method: TreasuryMethod) -> i64 {
        match method {
            TreasuryMethod::Cash => self.cash_minor,
            TreasuryMethod::Card => self.card_minor,
            TreasuryMethod::Bank => self.bank_minor,
            TreasuryMethod::Wallet => self.wallet_minor,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreasuryEntryType {
    Initial,
    AdminDeposit,
    AdminWithdrawal,
    Sale,
    Refund,
    DebtCollection,
    StockPurchase,
}

impl TreasuryEntryType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initial => "initial",
            Self::AdminDeposit => "admin_deposit",
            Self::AdminWithdrawal => "admin_withdrawal",
            Self::Sale => "sale",
            Self::Refund => "refund",
            Self::DebtCollection => "debt_collection",
            Self::StockPurchase => "stock_purchase",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "initial" => Some(Self::Initial),
            "admin_deposit" => Some(Self::AdminDeposit),
            "admin_withdrawal" => Some(Self::AdminWithdrawal),
            "sale" => Some(Self::Sale),
            "refund" => Some(Self::Refund),
            "debt_collection" => Some(Self::DebtCollection),
            "stock_purchase" => Some(Self::StockPurchase),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TreasuryEntry {
    pub id: i64,
    pub method: TreasuryMethod,
    pub delta_minor: i64,
    pub balance_after_minor: i64,
    pub entry_type: TreasuryEntryType,
    pub shift_id: Option<i64>,
    pub actor_id: Option<i64>,
    pub reason: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PurchaseSourceKind {
    PosComponent,
    External,
}

impl PurchaseSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PosComponent => "pos_component",
            Self::External => "external",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pos_component" => Some(Self::PosComponent),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PurchasePayment {
    pub source_kind: PurchaseSourceKind,
    pub method: TreasuryMethod,
    pub amount_minor: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PurchaseLineInput {
    pub product_id: i64,
    pub quantity: i64,
    pub unit_cost_minor: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PurchaseReceiptLine {
    pub product_name: String,
    pub product_sku: String,
    pub quantity: i64,
    pub unit_cost_minor: i64,
    pub total_cost_minor: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PurchaseReceiptPayment {
    pub source_kind: PurchaseSourceKind,
    pub method: TreasuryMethod,
    pub amount_minor: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PurchaseReceipt {
    pub id: i64,
    pub total_cost_minor: i64,
    pub supplier_reference: Option<String>,
    pub note: Option<String>,
    pub created_at: i64,
    pub lines: Vec<PurchaseReceiptLine>,
    pub payments: Vec<PurchaseReceiptPayment>,
}
