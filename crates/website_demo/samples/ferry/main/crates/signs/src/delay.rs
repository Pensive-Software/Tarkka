//! What a screen says when a boat is late.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Norwegian,
    German,
}

pub fn text(minutes: u32) -> String {
    match minutes {
        0 => "On time".into(),
        1 => "1 minute late".into(),
        _ => format!("{minutes} minutes late"),
    }
}
