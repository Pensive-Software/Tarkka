//! Finds the links in text that has no markup for them: addresses, and numbers such as `#12`.

use std::{iter, ops::Range};

use linkify::{LinkFinder, LinkKind};

use crate::{Link, Text};

/// Turns what reads as a link into one, leaving out code and what's a link already. `#12` is one
/// when `references` says so.
pub(crate) fn link(text: &mut Text, references: bool) {
    let taken = text
        .spans
        .iter()
        .filter(|span| span.style.code || span.link.is_some())
        .map(|span| span.range.clone());
    let end = text.text.len();
    let mut links = Vec::new();
    let mut start = 0;
    for taken in taken.chain(iter::once(end..end)) {
        find(&text.text, start..taken.start, references, &mut links);
        start = taken.end;
    }
    text.link(links);
}

/// Adds the links in the `free` part of `text`.
fn find(text: &str, free: Range<usize>, references: bool, links: &mut Vec<(Range<usize>, Link)>) {
    let first = links.len();
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]);
    for link in finder.links(&text[free.clone()]) {
        if let Some(to) = Link::to(link.as_str()) {
            links.push((free.start + link.start()..free.start + link.end(), to));
        }
    }
    let mut more = Vec::new();
    if text[free.clone()].contains("www.") {
        more.extend(bare_addresses(text, free.clone(), &finder));
    }
    if references {
        more.extend(numbers(text, free));
    }
    let found = links.split_off(first);
    more.retain(|(range, _)| {
        !(found.iter()).any(|(link, _)| link.start < range.end && range.start < link.end)
    });
    links.extend(found);
    links.extend(more);
    links[first..].sort_by_key(|(range, _)| range.start);
}

/// Addresses written without their `https://`, from their `www.`.
fn bare_addresses(
    text: &str,
    free: Range<usize>,
    finder: &LinkFinder,
) -> Vec<(Range<usize>, Link)> {
    const SCHEME: &str = "https://";
    let starts = text[free.clone()].match_indices("www.").map(|(at, _)| at);
    starts
        .map(|at| free.start + at)
        .filter(|&at| starts_word(text, at))
        .filter_map(|at| {
            let rest = &text[at..free.end];
            let word = &rest[..rest.find(char::is_whitespace).unwrap_or(rest.len())];
            // With a scheme, it ends where any other address would.
            let address = format!("{SCHEME}{word}");
            let link = finder.links(&address).next()?;
            let length = link.end() - SCHEME.len();
            // Anything may follow `www.`, but only a name with a dot in it is a page.
            word.get(4..length)?
                .contains('.')
                .then(|| (at..at + length, Link::Address(link.as_str().into())))
        })
        .collect()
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
    !text[..at].ends_with(|c: char| is_word(c) || matches!(c, '/' | '.' | '&' | '#' | '@' | ':'))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
