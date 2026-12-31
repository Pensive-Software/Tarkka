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
    #[error("the terminal didn't answer in time")]
    TimedOut,
    #[error("the bank can't be reached")]
    BankUnreachable,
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
            68 => Self::TimedOut,
            91 => Self::BankUnreachable,
            _ => Self::Failed(code),
        }
    }

    /// Whether the same charge could go through a moment later.
    pub fn is_temporary(&self) -> bool {
        matches!(self, Self::TimedOut | Self::BankUnreachable)
    }
}
