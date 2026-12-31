//! Takes turns between the languages on one screen.

use std::time::Duration;

use crate::delay::Language;

/// How long each language stays up.
const TURN: Duration = Duration::from_secs(5);

const ORDER: [Language; 3] = [Language::English, Language::Norwegian, Language::German];

/// The language to show on a screen that has been on for `on_for`.
pub fn language_at(on_for: Duration) -> Language {
    let turn = on_for.as_secs() / TURN.as_secs();
    ORDER[turn as usize % ORDER.len()]
}
