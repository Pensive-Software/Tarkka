//! Takes turns between the languages on one screen.

use std::time::Duration;

use crate::delay::Language;

/// How long each language stays up, which is enough to read a delay twice.
const TURN: Duration = Duration::from_secs(8);

/// The local language goes first, for a glance on the way to the boat.
const ORDER: [Language; 3] = [Language::Norwegian, Language::English, Language::German];

/// The language to show on a screen that has been on for `on_for`.
pub fn language_at(on_for: Duration) -> Language {
    let turn = on_for.as_secs() / TURN.as_secs();
    ORDER[turn as usize % ORDER.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_over_after_the_last_language() {
        assert_eq!(language_at(Duration::ZERO), Language::Norwegian);
        assert_eq!(language_at(TURN), Language::English);
        assert_eq!(language_at(TURN * 3), Language::Norwegian);
    }
}
