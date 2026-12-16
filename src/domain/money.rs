use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Sub, SubAssign};

use serde::{Deserialize, Serialize};

/// Money in integer piastres. No floating point is used anywhere.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Hash,
)]
pub struct Money(pub i64);

impl Money {
    pub const ZERO: Money = Money(0);

    pub fn minor(self) -> i64 {
        self.0
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub fn is_positive(self) -> bool {
        self.0 > 0
    }

    pub fn checked_add(self, other: Money) -> Option<Money> {
        self.0.checked_add(other.0).map(Money)
    }

    pub fn checked_mul(self, qty: i64) -> Option<Money> {
        self.0.checked_mul(qty).map(Money)
    }

    /// Format as `1,234.50` with Western digits.
    pub fn amount(self) -> String {
        format_minor(self.0)
    }

    pub fn with_symbol(self, symbol: &str) -> String {
        format!("{} {}", self.amount(), symbol)
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", format_minor(self.0))
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Self) -> Self::Output {
        Money(self.0.saturating_add(rhs.0))
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, rhs: Self) {
        self.0 = self.0.saturating_add(rhs.0);
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Self) -> Self::Output {
        Money(self.0.saturating_sub(rhs.0))
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, rhs: Self) {
        self.0 = self.0.saturating_sub(rhs.0);
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Self {
        iter.fold(Money::ZERO, |a, b| a + b)
    }
}

impl From<i64> for Money {
    fn from(value: i64) -> Self {
        Money(value)
    }
}

impl From<Money> for i64 {
    fn from(value: Money) -> Self {
        value.0
    }
}

/// Format piastres as whole EGP: 123456 -> "1,235" (half-up).
///
/// The unit of the POS is the Egyptian pound; sub-pound remainders are never
/// shown to the user. Financial write paths keep stored amounts whole.
pub fn format_minor(minor: i64) -> String {
    let abs = minor.unsigned_abs();
    let whole = (abs + 50) / 100;
    let negative = minor < 0 && whole > 0;
    let whole_str = whole.to_string();
    let mut grouped = String::new();
    for (idx, ch) in whole_str.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let grouped: String = grouped.chars().rev().collect();
    format!("{}{}", if negative { "-" } else { "" }, grouped)
}

pub(crate) fn div_round_half_up_i128(numerator: i128, denominator: i128) -> i128 {
    if denominator <= 0 {
        return 0;
    }
    let n = numerator.max(0);
    (n + denominator / 2) / denominator
}

/// Integer half-up division for non-negative values.
#[cfg(test)]
fn div_round_half_up(numerator: i64, denominator: i64) -> i64 {
    div_round_half_up_i128(numerator as i128, denominator as i128) as i64
}

/// Tax portion for a line base amount.
///
/// Exclusive: tax = round(base * rate / 10_000).
/// Inclusive: tax = round(base * rate / (10_000 + rate)).
#[cfg(test)]
pub fn tax_for_line(base_minor: i64, rate_bps: i64, inclusive: bool, enabled: bool) -> i64 {
    if !enabled || rate_bps <= 0 || base_minor <= 0 {
        return 0;
    }
    let numerator = base_minor as i128 * rate_bps as i128;
    let denominator = if inclusive {
        10_000i128 + rate_bps as i128
    } else {
        10_000
    };
    div_round_half_up_i128(numerator, denominator).clamp(0, i64::MAX as i128) as i64
}

/// Split an amount proportionally by quantity, rounding half up, never exceeding the total.
pub fn proportional_amount(total_minor: i64, remaining_qty: i64, take_qty: i64) -> i64 {
    if remaining_qty <= 0 || take_qty <= 0 || total_minor <= 0 {
        return 0;
    }
    if take_qty >= remaining_qty {
        return total_minor;
    }
    let exact = div_round_half_up_i128(
        total_minor as i128 * take_qty as i128,
        remaining_qty as i128,
    );
    // Refunds are paid in whole Egyptian pounds.
    let whole = ((exact + 50) / 100) * 100;
    whole.clamp(0, total_minor as i128) as i64
}

/// Parse a user-entered whole Egyptian pound amount such as `"12"` or
/// `"1,234"` into stored piastres.
///
/// Decimal points and signs are rejected: the POS has no sub-pound tender.
pub fn parse_amount(input: &str) -> Option<Money> {
    let normalized = crate::domain::text::normalize_digits(input);
    let trimmed = normalized.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') || trimmed.starts_with('+') {
        return None;
    }
    if trimmed.contains('.') {
        return None;
    }
    let digits = if trimmed.contains(',') {
        let groups: Vec<&str> = trimmed.split(',').collect();
        if !groups.iter().enumerate().all(|(index, group)| {
            !group.is_empty()
                && group.len() <= 3
                && (index == 0 || group.len() == 3)
                && group.chars().all(|c| c.is_ascii_digit())
        }) {
            return None;
        }
        groups.concat()
    } else {
        if !trimmed.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        trimmed.to_string()
    };
    let egp = digits.parse::<i64>().ok()?;
    Some(Money(egp.checked_mul(100)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_money() {
        assert_eq!(format_minor(123456), "1,235");
        assert_eq!(format_minor(100), "1");
        assert_eq!(format_minor(-250), "-3");
        assert_eq!(format_minor(-1), "0");
    }

    #[test]
    fn parses_amounts() {
        assert_eq!(parse_amount("12"), Some(Money(1200)));
        assert_eq!(parse_amount("1,234"), Some(Money(123400)));
        assert_eq!(parse_amount("1,234,567"), Some(Money(123456700)));
        assert_eq!(parse_amount("12.5"), None);
        assert_eq!(parse_amount("12.50"), None);
        assert_eq!(parse_amount("12.345"), None);
        assert_eq!(parse_amount("-1"), None);
        assert_eq!(parse_amount("+1"), None);
        assert_eq!(parse_amount("abc"), None);
        assert_eq!(parse_amount(""), None);
        assert_eq!(parse_amount("   "), None);
        assert_eq!(parse_amount(","), None);
        assert_eq!(parse_amount("1,"), None);
        assert_eq!(parse_amount(",1"), None);
        assert_eq!(parse_amount("1,2"), None);
        assert_eq!(parse_amount("1,234,56"), None);
        assert_eq!(parse_amount("1."), None);
        assert_eq!(parse_amount(".5"), None);
        assert_eq!(
            parse_amount("92233720368547758"),
            Some(Money(9223372036854775800))
        );
        assert_eq!(parse_amount("92233720368547759"), None);
    }

    #[test]
    fn rounds_half_up() {
        assert_eq!(div_round_half_up(5, 2), 3);
        assert_eq!(div_round_half_up(4, 2), 2);
        assert_eq!(div_round_half_up(0, 10), 0);
        assert_eq!(div_round_half_up(i64::MAX, 1), i64::MAX);
        assert_eq!(div_round_half_up(i64::MAX, 2), i64::MAX / 2 + 1);
    }

    #[test]
    fn taxes_inclusive_and_exclusive() {
        // 100.00 at 14% exclusive -> 14.00
        assert_eq!(tax_for_line(10_000, 1400, false, true), 1_400);
        // 100.00 inclusive of 14% -> 12.28 (10000*1400/11400 = 1228.07)
        assert_eq!(tax_for_line(10_000, 1400, true, true), 1_228);
        assert_eq!(tax_for_line(10_000, 1400, true, false), 0);
    }

    #[test]
    fn proportional_refunds() {
        assert_eq!(proportional_amount(1000, 3, 1), 300);
        assert_eq!(proportional_amount(1000, 3, 2), 700);
        assert_eq!(proportional_amount(1000, 3, 3), 1000);
        assert_eq!(proportional_amount(1, 2, 1), 0);
        assert_eq!(proportional_amount(1, 2, 2), 1);
        assert_eq!(proportional_amount(0, 2, 1), 0);
    }
}
