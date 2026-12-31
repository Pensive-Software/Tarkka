//! Takes the payment for an order.

use std::thread;

use tracing::{info, warn};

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
    let mut waits = config.retry_waits();
    let mut attempt = 1;
    loop {
        show(Screen::Paying { attempt });
        let error = match terminal.charge(&charge) {
            Ok(receipt) => {
                info!(order = order.id, attempt, "paid");
                return Ok(receipt);
            }
            Err(error) => error,
        };
        let Some(wait) = waits.next().filter(|_| error.is_temporary()) else {
            return Err(error);
        };
        warn!(order = order.id, attempt, %error, ?wait, "trying again");
        thread::sleep(wait);
        attempt += 1;
    }
}
