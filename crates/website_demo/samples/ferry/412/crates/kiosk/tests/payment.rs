use std::collections::VecDeque;

use kiosk::{
    config::Config,
    order::{Line, Order},
    payment,
    terminal::{Charge, Receipt, Terminal, TerminalError},
};

type Answer = Result<Receipt, TerminalError>;

/// Gives these answers, one for each charge.
struct Scripted(VecDeque<Answer>);

impl Terminal for Scripted {
    fn charge(&mut self, _: &Charge) -> Answer {
        self.0.pop_front().expect("nobody should charge again")
    }
}

fn approved() -> Answer {
    Ok(Receipt {
        approval_code: "7K2Q".into(),
    })
}

fn pay(answers: impl Into<VecDeque<Answer>>) -> Answer {
    let order = Order {
        id: 1042,
        lines: vec![Line {
            ticket: "Return".into(),
            count: 2,
            cents_each: 1450,
        }],
    };
    let mut terminal = Scripted(answers.into());
    payment::take(&order, &mut terminal, &Config::default(), |_| {})
}

#[test]
fn a_payment_that_works_gives_a_receipt() {
    assert_eq!(pay([approved()]), approved());
}

#[test]
fn a_declined_card_fails() {
    let declined = Err(TerminalError::Declined);
    assert_eq!(pay([declined.clone()]), declined);
}

#[test]
fn a_payment_that_times_out_is_tried_again() {
    assert_eq!(pay([Err(TerminalError::TimedOut), approved()]), approved());
}

#[test]
fn it_gives_up_after_three_attempts() {
    let unreachable = Err(TerminalError::BankUnreachable);
    assert_eq!(pay(vec![unreachable.clone(); 3]), unreachable);
}
