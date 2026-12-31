//! Prices, and adding them up.

/// In euros.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price(pub f64);

impl Price {
    pub fn with_tax(self, percent: f64) -> Self {
        Self(self.0 * (1.0 + percent / 100.0))
    }
}

pub fn total(prices: &[Price]) -> Price {
    Price(prices.iter().map(|price| price.0).sum())
}

pub fn label(price: Price) -> String {
    format!("€{:.2}", price.0)
}
