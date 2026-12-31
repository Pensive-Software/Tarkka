//! What the kiosk shows.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    Tickets,
    Paying,
    Paid { approval_code: String },
    Failed,
}

impl Screen {
    pub fn message(&self) -> String {
        match self {
            Self::Start => "Touch to begin".into(),
            Self::Tickets => "Where are you going?".into(),
            Self::Paying => "Follow the steps on the card reader".into(),
            Self::Paid { approval_code } => format!("Paid. Your code is {approval_code}."),
            Self::Failed => "That didn't work. Please pay at the counter.".into(),
        }
    }
}
