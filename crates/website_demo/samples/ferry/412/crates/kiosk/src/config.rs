//! What can be set for each kiosk, in its `kiosk.toml`.

use std::time::Duration;

use serde::Deserialize;

use crate::retry;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub currency: String,
    pub idle_secs: u64,
    pub payment_attempts: usize,
    pub retry_ms: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            currency: "EUR".into(),
            idle_secs: 60,
            payment_attempts: 3,
            retry_ms: 250,
        }
    }
}

impl Config {
    pub fn idle_after(&self) -> Duration {
        Duration::from_secs(self.idle_secs)
    }

    /// How long to wait before each attempt after the first.
    pub fn retry_waits(&self) -> impl Iterator<Item = Duration> {
        retry::waits(Duration::from_millis(self.retry_ms)).take(self.payment_attempts - 1)
    }
}
