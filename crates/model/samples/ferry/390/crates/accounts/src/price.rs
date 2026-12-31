//! Prices, and adding them up.

use std::{fmt, iter::Sum};

/// In cents, so that adding many of them never loses one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Price(pub i64);

impl Price {
    /// Rounds half a cent up. `percent` is in hundredths, so 2,100 is 21%.
    pub fn with_tax(self, percent: i64) -> Self {
        Self(self.0 + (self.0 * percent + 5_000).div_euclid(10_000))
    }
}

impl Sum for Price {
    fn sum<I: Iterator<Item = Self>>(prices: I) -> Self {
        Self(prices.map(|price| price.0).sum())
    }
}

impl fmt::Display for Price {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let cents = self.0.unsigned_abs();
        write!(f, "{sign}€{}.{:02}", cents / 100, cents % 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_times_ten_cents_is_a_euro() {
        let total: Price = [Price(10); 10].into_iter().sum();
        assert_eq!(total.to_string(), "€1.00");
    }

    #[test]
    fn tax_rounds_half_a_cent_up() {
        assert_eq!(Price(50).with_tax(2_100), Price(61));
    }

    #[test]
    fn a_refund_keeps_its_sign() {
        assert_eq!(Price(-5).to_string(), "-€0.05");
    }
}
