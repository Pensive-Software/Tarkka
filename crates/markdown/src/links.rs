//! Finds the links in text that has no markup for them: addresses, and numbers such as `#12`.

use std::ops::Range;

use linkify::{LinkFinder, LinkKind};

use crate::Link;

/// The links in `text`, in order. `#12` is one when `references` says so.
pub(crate) fn find(text: &str, references: bool) -> Vec<(Range<usize>, Link)> {
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]);
    let mut links = Vec::new();
    for span in finder.spans(text) {
        let range = span.start()..span.end();
        if span.kind().is_some() {
            links.extend(Link::to(span.as_str()).map(|link| (range, link)));
        } else if references {
            links.extend(numbers(text, range));
        }
    }
    links
}

/// Numbers of issues and pull requests, such as `#12`.
fn numbers(text: &str, free: Range<usize>) -> impl Iterator<Item = (Range<usize>, Link)> {
    let marks = text[free.clone()].match_indices('#');
    marks.filter_map(move |(at, _)| {
        let at = free.start + at;
        let rest = &text[at + 1..free.end];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let ends = !text[at + 1 + digits..].starts_with(is_word);
        let number = rest[..digits].parse().ok()?;
        (starts_word(text, at) && ends).then(|| (at..at + 1 + digits, Link::Reference(number)))
    })
}

fn starts_word(text: &str, at: usize) -> bool {
    !text[..at].ends_with(|c: char| is_word(c) || matches!(c, '/' | '&' | '#'))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
