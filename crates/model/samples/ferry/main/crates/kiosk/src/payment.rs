//! Takes the payment for an order.

use tracing::info;

use crate::{
    config::Config,
    order::Order,
    screen::Screen,
    terminal::{Charge, Receipt, Terminal, TerminalError},
};

/// Charges the card for everything in `order`.
pub fn take(
    order: &Order,
    terminal: &mut dyn Terminal,
    config: &Config,
    mut show: impl FnMut(Screen),
) -> Result<Receipt, TerminalError> {
    let charge = Charge {
        cents: order.total_cents(),
        currency: config.currency.clone(),
        reference: format!("Ferry {}", order.id),
    };
    show(Screen::Paying);
    let receipt = terminal.charge(&charge)?;
    info!(order = order.id, "paid");
    Ok(receipt)
}
