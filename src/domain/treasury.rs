#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TreasurySummary {
    pub total_minor: i64,
}

impl TreasurySummary {
    pub fn total_minor(&self) -> i64 {
        self.total_minor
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
    PosCash,
    External,
}

impl PurchaseSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PosCash => "pos_cash",
            Self::External => "external",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pos_cash" => Some(Self::PosCash),
            "external" => Some(Self::External),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PurchasePayment {
    pub source_kind: PurchaseSourceKind,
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
