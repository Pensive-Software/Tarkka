//! What a screen says when a boat is late.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Norwegian,
    German,
}

pub fn text(minutes: u32, language: Language) -> String {
    use Language::{English, German, Norwegian};
    match (language, minutes) {
        (English, 0) => "On time".into(),
        (English, 1) => "1 minute late".into(),
        (English, _) => format!("{minutes} minutes late"),
        (Norwegian, 0) => "I rute".into(),
        (Norwegian, 1) => "1 minutt forsinket".into(),
        (Norwegian, _) => format!("{minutes} minutter forsinket"),
        (German, 0) => "Pünktlich".into(),
        (German, 1) => "1 Minute verspätet".into(),
        (German, _) => format!("{minutes} Minuten verspätet"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_minute_is_singular() {
        assert_eq!(text(1, Language::English), "1 minute late");
        assert_eq!(text(1, Language::German), "1 Minute verspätet");
        assert_eq!(text(2, Language::German), "2 Minuten verspätet");
    }
}
