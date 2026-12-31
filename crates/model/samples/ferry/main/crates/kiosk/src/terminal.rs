//! The card reader under the screen.

use thiserror::Error;

#[derive(Clone, Debug)]
pub struct Charge {
    pub cents: u64,
    pub currency: String,
    /// What the bank statement says.
    pub reference: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub approval_code: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum TerminalError {
    #[error("the card was declined")]
    Declined,
    #[error("the terminal failed with code {0}")]
    Failed(u8),
}

pub trait Terminal {
    fn charge(&mut self, charge: &Charge) -> Result<Receipt, TerminalError>;
}

impl TerminalError {
    /// `code` is the two digits the terminal answers with when a charge doesn't go through.
    pub fn from_code(code: u8) -> Self {
        match code {
            // Refused, not enough money, and expired.
            5 | 51 | 54 => Self::Declined,
            _ => Self::Failed(code),
        }
    }
}
