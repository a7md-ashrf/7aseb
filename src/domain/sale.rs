use serde::{Deserialize, Serialize};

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
    pub normal_price_minor: i64,
    pub unit_price_minor: i64,
    pub quantity: i64,
    pub cost_minor: i64,
    pub stock_available: i64,
    pub is_active: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Cart {
    pub lines: Vec<CartLine>,
}

impl Cart {
    pub fn total_quantity(&self) -> i64 {
        self.lines
            .iter()
            .fold(0i64, |total, line| total.saturating_add(line.quantity))
    }

    pub fn find_mut(&mut self, product_id: i64) -> Option<&mut CartLine> {
        self.lines.iter_mut().find(|l| l.product_id == product_id)
    }

    pub fn add(&mut self, line: CartLine) {
        if let Some(existing) = self.find_mut(line.product_id) {
            existing.quantity = existing.quantity.saturating_add(line.quantity);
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

    /// Merge duplicate product lines by summing their quantities so stock
    /// validation sees the total demand per product, not per line.
    pub fn coalesce_duplicates(&mut self) {
        let mut merged: Vec<CartLine> = Vec::with_capacity(self.lines.len());
        for line in self.lines.drain(..) {
            if let Some(existing) = merged.iter_mut().find(|l| l.product_id == line.product_id) {
                existing.quantity = existing.quantity.saturating_add(line.quantity);
            } else {
                merged.push(line);
            }
        }
        self.lines = merged;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PricedLine {
    pub product_id: i64,
    pub name: String,
    pub sku: String,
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
    /// Merchandise total before discounts, checked during pricing.
    pub gross_subtotal_minor: i64,
    pub tax_total_minor: i64,
    pub total_minor: i64,
    /// True when any intermediate total could not be represented as `i64`.
    /// Checkout must reject the quote instead of committing saturated money.
    pub has_overflow: bool,
}

impl Quote {
    /// Merchandise total before product discounts, for display only.
    pub fn gross_subtotal_minor(&self) -> i64 {
        self.gross_subtotal_minor
    }
}

/// Price a cart authoritatively. All arithmetic is integer.
///
/// Tax is calculated for the invoice and then allocated to lines by largest
/// remainder. Every line tax is a whole Egyptian pound, so receipts and
/// refunds never contain sub-pound residue.
pub fn quote(cart: &Cart, tax: TaxConfig) -> Quote {
    let mut lines = Vec::with_capacity(cart.lines.len());
    let mut tax_parts: Vec<(usize, i64, i128)> = Vec::new();
    let mut tax_numerator_sum = 0i128;
    let mut has_overflow = false;
    let enabled = tax.enabled && tax.rate_bps > 0;
    let denominator = if tax.inclusive {
        10_000i128 + tax.rate_bps as i128
    } else {
        10_000i128
    };

    for line in &cart.lines {
        let base = line
            .unit_price_minor
            .checked_mul(line.quantity)
            .unwrap_or_else(|| {
                has_overflow = true;
                line.unit_price_minor.saturating_mul(line.quantity)
            });
        let discount_unit = (line.normal_price_minor - line.unit_price_minor).max(0);
        let discount = discount_unit.checked_mul(line.quantity).unwrap_or_else(|| {
            has_overflow = true;
            discount_unit.saturating_mul(line.quantity)
        });
        if enabled && base > 0 {
            let numerator = base as i128 * tax.rate_bps as i128;
            tax_numerator_sum = tax_numerator_sum.checked_add(numerator).unwrap_or_else(|| {
                has_overflow = true;
                i128::MAX / 2
            });
            let floor_piastres = numerator / denominator;
            let remainder = numerator % denominator;
            tax_parts.push((
                lines.len(),
                (floor_piastres / 100) as i64,
                (floor_piastres % 100) * denominator + remainder,
            ));
        }
        lines.push(PricedLine {
            product_id: line.product_id,
            name: line.name.clone(),
            sku: line.sku.clone(),
            quantity: line.quantity,
            unit_price_minor: line.unit_price_minor,
            discount_minor: discount,
            base_minor: base,
            tax_minor: 0,
            final_amount_minor: base,
            cost_minor: line.cost_minor,
        });
    }

    let invoice_units = if tax_parts.is_empty() {
        0
    } else {
        crate::domain::money::div_round_half_up_i128(tax_numerator_sum, denominator * 100)
    };
    let allocated: i128 = tax_parts.iter().map(|(_, units, _)| *units as i128).sum();
    // A saturated quote is rejected by checkout; never iterate a saturated
    // remainder one unit at a time.
    let mut remaining = if has_overflow {
        0
    } else {
        invoice_units.saturating_sub(allocated)
    };

    tax_parts.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let count = tax_parts.len();
    let mut extra = vec![0i64; count];
    let mut index = 0usize;
    while remaining > 0 && count > 0 {
        extra[index % count] += 1;
        remaining -= 1;
        index += 1;
    }
    for (position, (line_index, units, _)) in tax_parts.iter().enumerate() {
        let tax_units = units + extra[position];
        let tax_amount = tax_units.saturating_mul(100);
        let line = &mut lines[*line_index];
        line.tax_minor = tax_amount;
        if !tax.inclusive {
            line.final_amount_minor =
                line.base_minor.checked_add(tax_amount).unwrap_or_else(|| {
                    has_overflow = true;
                    line.base_minor.saturating_add(tax_amount)
                });
        }
    }

    let mut subtotal = 0i64;
    let mut discount_total = 0i64;
    let mut tax_total = 0i64;
    let mut total = 0i64;
    for line in &lines {
        subtotal = subtotal.checked_add(line.base_minor).unwrap_or_else(|| {
            has_overflow = true;
            subtotal.saturating_add(line.base_minor)
        });
        discount_total = discount_total
            .checked_add(line.discount_minor)
            .unwrap_or_else(|| {
                has_overflow = true;
                discount_total.saturating_add(line.discount_minor)
            });
        tax_total = tax_total.checked_add(line.tax_minor).unwrap_or_else(|| {
            has_overflow = true;
            tax_total.saturating_add(line.tax_minor)
        });
        total = total
            .checked_add(line.final_amount_minor)
            .unwrap_or_else(|| {
                has_overflow = true;
                total.saturating_add(line.final_amount_minor)
            });
    }

    // The displayed pre-discount subtotal is an intermediate total too: it
    // must flag overflow rather than silently saturating to i64::MAX.
    let gross_subtotal = subtotal.checked_add(discount_total).unwrap_or_else(|| {
        has_overflow = true;
        subtotal.saturating_add(discount_total)
    });

    Quote {
        lines,
        subtotal_minor: subtotal,
        discount_total_minor: discount_total,
        gross_subtotal_minor: gross_subtotal,
        tax_total_minor: tax_total,
        total_minor: total,
        has_overflow,
    }
}

/// Allocate a cart-level offer across lines by largest remainder, in whole EGP.
pub fn allocate_offer(
    lines: &[PricedLine],
    offer_minor: i64,
) -> Result<Vec<i64>, crate::domain::errors::AppError> {
    use crate::domain::errors::AppError;
    if offer_minor < 0 {
        return Err(AppError::new("error.invalid_amount"));
    }
    let total = lines.iter().try_fold(0i128, |total, line| {
        total.checked_add(line.final_amount_minor as i128)
    });
    let total = total.ok_or_else(|| AppError::new("error.numeric_overflow"))?;
    if offer_minor as i128 > total {
        return Err(AppError::new("error.offer_exceeds_total"));
    }
    if offer_minor == 0 || lines.is_empty() {
        return Ok(vec![0; lines.len()]);
    }
    let mut allocations = Vec::with_capacity(lines.len());
    let mut remainders = Vec::with_capacity(lines.len());
    let mut allocated = 0i128;
    for (index, line) in lines.iter().enumerate() {
        let numerator = (offer_minor as i128)
            .checked_mul(line.final_amount_minor as i128)
            .ok_or_else(|| AppError::new("error.numeric_overflow"))?;
        let floor = numerator / total;
        let remainder = numerator % total;
        allocations.push(floor);
        allocated += floor;
        remainders.push((index, remainder));
    }
    remainders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut remaining = offer_minor as i128 - allocated;
    let mut position = 0usize;
    while remaining > 0 {
        let index = remainders[position % remainders.len()].0;
        if allocations[index] < lines[index].final_amount_minor as i128 {
            allocations[index] += 1;
            remaining -= 1;
        }
        position += 1;
        if position > remainders.len() * 2 && remaining > 0 {
            return Err(AppError::new("error.numeric_overflow"));
        }
    }
    allocations
        .into_iter()
        .map(|value| i64::try_from(value).map_err(|_| AppError::new("error.numeric_overflow")))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaymentMethod {
    Cash,
    Card,
    Credit,
}

impl PaymentMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            PaymentMethod::Cash => "cash",
            PaymentMethod::Card => "card",
            PaymentMethod::Credit => "credit",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "cash" => Some(PaymentMethod::Cash),
            "card" => Some(PaymentMethod::Card),
            "credit" => Some(PaymentMethod::Credit),
            _ => None,
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            PaymentMethod::Cash => "cash",
            PaymentMethod::Card => "card",
            PaymentMethod::Credit => "credit",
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
    pub offer_discount_minor: i64,
    pub offer_note: Option<String>,
    pub offered_by_user_id: Option<i64>,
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

impl Sale {
    /// Merchandise total before product discounts, for display only.
    pub fn gross_subtotal_minor(&self) -> i64 {
        self.subtotal_minor
            .saturating_add(self.discount_total_minor)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaleItem {
    pub id: i64,
    pub sale_id: i64,
    /// Live product link. NULL after a hard delete; original identity remains.
    pub product_id: Option<i64>,
    pub original_product_id: i64,
    pub name_snapshot: String,
    pub sku_snapshot: String,
    pub unit_snapshot: String,
    pub unit_price_minor: i64,
    pub discount_minor: i64,
    pub quantity: i64,
    pub tax_minor: i64,
    pub final_amount_minor: i64,
    pub offer_allocated_minor: i64,
    pub cost_snapshot_minor: i64,
    pub refunded_quantity: i64,
    pub refunded_amount_minor: i64,
}

impl SaleItem {
    pub fn remaining_quantity(&self) -> i64 {
        (self.quantity - self.refunded_quantity).max(0)
    }

    pub fn remaining_amount_minor(&self) -> i64 {
        (self.final_amount_minor - self.offer_allocated_minor - self.refunded_amount_minor).max(0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaleDetail {
    pub sale: Sale,
    pub items: Vec<SaleItem>,
    pub debt: Option<crate::domain::debt::DebtSummary>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreditSaleRequest {
    pub customer_id: Option<i64>,
    pub system_user_id: Option<i64>,
    pub new_customer_name: Option<String>,
    pub deposit_amount_minor: i64,
    pub deposit_method: Option<PaymentMethod>,
    pub cash_received_minor: Option<i64>,
    pub due_at: Option<i64>,
    pub note: Option<String>,
    pub client_operation_id: String,
}

/// Inputs from the UI. Totals are always recalculated by the service.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckoutRequest {
    pub cart: Cart,
    pub payment_method: PaymentMethod,
    pub cash_received_minor: Option<i64>,
    pub credit: Option<CreditSaleRequest>,
    pub offer_discount_minor: i64,
    pub offer_note: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discounted_display_subtotal_reconciles_to_total_for_both_tax_modes() {
        let cart = Cart {
            lines: vec![CartLine {
                product_id: 1,
                name: "Discounted".to_string(),
                sku: "P000001".to_string(),
                normal_price_minor: 10_000,
                unit_price_minor: 8_000,
                quantity: 1,
                cost_minor: 4_000,
                stock_available: 10,
                is_active: true,
            }],
        };
        for inclusive in [true, false] {
            let priced = quote(
                &cart,
                TaxConfig {
                    enabled: true,
                    rate_bps: 1400,
                    inclusive,
                },
            );
            assert_eq!(priced.subtotal_minor, 8_000);
            assert_eq!(priced.discount_total_minor, 2_000);
            assert_eq!(priced.gross_subtotal_minor(), 10_000);
            let displayed_total = priced.gross_subtotal_minor() - priced.discount_total_minor
                + if inclusive { 0 } else { priced.tax_total_minor };
            assert_eq!(displayed_total, priced.total_minor);
        }
    }

    #[test]
    fn unrepresentable_totals_are_flagged_for_checkout_rejection() {
        let cart = Cart {
            lines: vec![CartLine {
                product_id: 1,
                name: "Huge".to_string(),
                sku: "P000001".to_string(),
                normal_price_minor: i64::MAX,
                unit_price_minor: i64::MAX,
                quantity: 2,
                cost_minor: 0,
                stock_available: 2,
                is_active: true,
            }],
        };
        assert!(quote(&cart, TaxConfig::default()).has_overflow);
    }

    #[test]
    fn gross_subtotal_overflow_is_flagged_even_when_components_fit() {
        let cart = Cart {
            lines: vec![CartLine {
                product_id: 1,
                name: "Huge discount".to_string(),
                sku: "P000001".to_string(),
                normal_price_minor: 5_000_000_000_000_000_000,
                unit_price_minor: 2_500_000_000_000_000_000,
                quantity: 2,
                cost_minor: 0,
                stock_available: 2,
                is_active: true,
            }],
        };
        let priced = quote(&cart, TaxConfig::default());
        assert_eq!(priced.subtotal_minor, 5_000_000_000_000_000_000);
        assert_eq!(priced.discount_total_minor, 5_000_000_000_000_000_000);
        assert!(priced.has_overflow);
    }
}
