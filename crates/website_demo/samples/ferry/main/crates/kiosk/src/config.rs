//! What can be set for each kiosk, in its `kiosk.toml`.

use std::time::Duration;

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub currency: String,
    pub idle_secs: u64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            currency: "EUR".into(),
            idle_secs: 60,
        }
    }
}

impl Config {
    pub fn idle_after(&self) -> Duration {
        Duration::from_secs(self.idle_secs)
    }
}
