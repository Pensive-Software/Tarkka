//! Finds what's typed in a search in a text, whatever the capitals of either.

use std::ops::Range;

/// Lowered a character at a time, since a whole word can come out otherwise.
pub(crate) fn lowered(text: &str) -> String {
    match text.is_ascii() {
        true => text.to_ascii_lowercase(),
        false => text.chars().flat_map(char::to_lowercase).collect(),
    }
}

/// The parts of `text` that are `words`, in order.
pub(crate) fn found_in(text: &str, words: &str) -> Vec<Range<usize>> {
    let words = lowered(words.trim());
    let mut found: Vec<Range<usize>> = Vec::new();
    for (start, _) in text.char_indices() {
        if found.last().is_some_and(|last| start < last.end) {
            continue;
        }
        let mut left = words.as_str();
        for (at, char) in text[start..].char_indices() {
            let rest = char
                .to_lowercase()
                .try_fold(left, |left, char| left.strip_prefix(char));
            let Some(rest) = rest else { break };
            left = rest;
            if left.is_empty() {
                found.push(start..start + at + char.len_utf8());
                break;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests;
