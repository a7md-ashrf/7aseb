use serde::{Deserialize, Serialize};

use crate::domain::money::{tax_for_line, Money};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaxConfig {
    pub enabled: bool,
    pub rate_bps: i64,
    pub inclusive: bool,
}

impl Default for TaxConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            rate_bps: 1400,
            inclusive: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CartLine {
    pub product_id: i64,
    pub name: String,
    pub sku: String,
    pub unit: String,
    pub normal_price_minor: i64,
    pub unit_price_minor: i64,
    pub quantity: i64,
    pub cost_minor: i64,
    pub stock_available: i64,
    pub is_active: bool,
}

impl CartLine {
    pub fn effective_price(&self) -> Money {
        Money(self.unit_price_minor)
    }

    pub fn base_minor(&self) -> i64 {
        self.unit_price_minor.saturating_mul(self.quantity)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cart {
    pub lines: Vec<CartLine>,
}

impl Cart {
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn total_quantity(&self) -> i64 {
        self.lines.iter().map(|l| l.quantity).sum()
    }

    pub fn find_mut(&mut self, product_id: i64) -> Option<&mut CartLine> {
        self.lines.iter_mut().find(|l| l.product_id == product_id)
    }

    pub fn add(&mut self, line: CartLine) {
        if let Some(existing) = self.find_mut(line.product_id) {
            existing.quantity += line.quantity;
        } else {
            self.lines.push(line);
        }
    }

    pub fn set_quantity(&mut self, product_id: i64, quantity: i64) {
        if quantity <= 0 {
            self.lines.retain(|l| l.product_id != product_id);
        } else if let Some(line) = self.find_mut(product_id) {
            line.quantity = quantity;
        }
    }

    pub fn remove(&mut self, product_id: i64) {
        self.lines.retain(|l| l.product_id != product_id);
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PricedLine {
    pub product_id: i64,
    pub name: String,
    pub sku: String,
    pub unit: String,
    pub quantity: i64,
    pub unit_price_minor: i64,
    pub discount_minor: i64,
    pub base_minor: i64,
    pub tax_minor: i64,
    pub final_amount_minor: i64,
    pub cost_minor: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Quote {
    pub lines: Vec<PricedLine>,
    pub subtotal_minor: i64,
    pub discount_total_minor: i64,
    pub tax_total_minor: i64,
    pub total_minor: i64,
}

impl Quote {
    pub fn total(&self) -> Money {
        Money(self.total_minor)
    }

    pub fn quantity(&self) -> i64 {
        self.lines.iter().map(|l| l.quantity).sum()
    }
}

/// Price a cart authoritatively. All arithmetic is integer.
pub fn quote(cart: &Cart, tax: TaxConfig) -> Quote {
    let mut lines = Vec::with_capacity(cart.lines.len());
    let mut subtotal = 0i64;
    let mut discount_total = 0i64;
    let mut tax_total = 0i64;
    let mut total = 0i64;

    for line in &cart.lines {
        let base = line.unit_price_minor.saturating_mul(line.quantity);
        let tax_amount = tax_for_line(base, tax.rate_bps, tax.inclusive, tax.enabled);
        let final_amount = if tax.enabled && !tax.inclusive {
            base.saturating_add(tax_amount)
        } else {
            base
        };
        let discount = (line.normal_price_minor - line.unit_price_minor).max(0) * line.quantity;
        subtotal = subtotal.saturating_add(base);
        discount_total = discount_total.saturating_add(discount);
        tax_total = tax_total.saturating_add(tax_amount);
        total = total.saturating_add(final_amount);
        lines.push(PricedLine {
            product_id: line.product_id,
            name: line.name.clone(),
            sku: line.sku.clone(),
            unit: line.unit.clone(),
            quantity: line.quantity,
            unit_price_minor: line.unit_price_minor,
            discount_minor: discount.max(0),
            base_minor: base,
            tax_minor: tax_amount,
            final_amount_minor: final_amount,
            cost_minor: line.cost_minor,
        });
    }

    Quote {
        lines,
        subtotal_minor: subtotal,
        discount_total_minor: discount_total,
        tax_total_minor: tax_total,
        total_minor: total,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaymentMethod {
    Cash,
    Card,
}

impl PaymentMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            PaymentMethod::Cash => "cash",
            PaymentMethod::Card => "card",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "card" => PaymentMethod::Card,
            _ => PaymentMethod::Cash,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaleStatus {
    Completed,
    PartiallyRefunded,
    FullyRefunded,
}

impl SaleStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            SaleStatus::Completed => "completed",
            SaleStatus::PartiallyRefunded => "partially_refunded",
            SaleStatus::FullyRefunded => "fully_refunded",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "partially_refunded" => SaleStatus::PartiallyRefunded,
            "fully_refunded" => SaleStatus::FullyRefunded,
            _ => SaleStatus::Completed,
        }
    }

    pub fn can_return(self) -> bool {
        !matches!(self, SaleStatus::FullyRefunded)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sale {
    pub id: i64,
    pub receipt_no: String,
    pub shift_id: i64,
    pub cashier_id: i64,
    pub cashier_name: String,
    pub subtotal_minor: i64,
    pub discount_total_minor: i64,
    pub tax_total_minor: i64,
    pub total_minor: i64,
    pub payment_method: PaymentMethod,
    pub cash_received_minor: Option<i64>,
    pub change_minor: Option<i64>,
    pub status: SaleStatus,
    pub return_window_days: i64,
    pub return_deadline_at: Option<i64>,
    pub tax_rate_bps: i64,
    pub tax_inclusive: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaleItem {
    pub id: i64,
    pub sale_id: i64,
    pub product_id: i64,
    pub name_snapshot: String,
    pub sku_snapshot: String,
    pub unit_snapshot: String,
    pub unit_price_minor: i64,
    pub discount_minor: i64,
    pub quantity: i64,
    pub tax_minor: i64,
    pub final_amount_minor: i64,
    pub cost_snapshot_minor: i64,
    pub refunded_quantity: i64,
    pub refunded_amount_minor: i64,
}

impl SaleItem {
    pub fn remaining_quantity(&self) -> i64 {
        (self.quantity - self.refunded_quantity).max(0)
    }

    pub fn remaining_amount_minor(&self) -> i64 {
        (self.final_amount_minor - self.refunded_amount_minor).max(0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaleDetail {
    pub sale: Sale,
    pub items: Vec<SaleItem>,
}

/// Inputs from the UI. Totals are always recalculated by the service.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckoutRequest {
    pub cart: Cart,
    pub payment_method: PaymentMethod,
    pub cash_received_minor: Option<i64>,
}
