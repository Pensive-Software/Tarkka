//! Splits HTML into its tags and the text between them, which is all of it that markdown uses.

use pulldown_cmark::{Event, Parser};

/// How much of the text after a `<` may be its tag. Otherwise text with many of them and nothing
/// that ends one would be read over and over.
const LONGEST_TAG: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Part<'a> {
    Text(String),
    Tag(Tag<'a>),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Tag<'a> {
    /// In lower case.
    pub name: String,
    pub closes: bool,
    attributes: &'a str,
}

impl Tag<'_> {
    /// The value of the attribute called `name`, which is empty for one that has none.
    pub fn attribute(&self, name: &str) -> Option<String> {
        let mut rest = self.attributes.trim_start();
        while !rest.is_empty() {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '=')
                .unwrap_or(rest.len());
            let (found, after) = rest.split_at(end);
            let value = after.trim_start().strip_prefix('=').map(str::trim_start);
            let (value, after) = match value {
                None => ("", after),
                Some(value) => match value.chars().next().filter(|c| matches!(c, '"' | '\'')) {
                    Some(quote) => {
                        let value = &value[1..];
                        value.split_once(quote).unwrap_or((value, ""))
                    }
                    None => value.split_at(value.find(char::is_whitespace).unwrap_or(value.len())),
                },
            };
            if found.eq_ignore_ascii_case(name) {
                return Some(unescape(value));
            }
            // An `=` with no name before it is skipped, so every turn takes something.
            rest = after.trim_start().trim_start_matches('=').trim_start();
        }
        None
    }
}

pub(crate) fn parts(html: &str) -> Vec<Part<'_>> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
        } else if let Some((tag, after)) = tag(rest) {
            if !text.is_empty() {
                parts.push(Part::Text(unescape(&std::mem::take(&mut text))));
            }
            parts.push(Part::Tag(tag));
            rest = after;
        } else {
            text.push('<');
            rest = &rest[1..];
        }
    }
    text.push_str(rest);
    if !text.is_empty() {
        parts.push(Part::Text(unescape(&text)));
    }
    parts
}

/// Whether there's anything in `html` but comments and space.
pub(crate) fn shows(html: &str) -> bool {
    parts(html).iter().any(|part| match part {
        Part::Text(text) => !text.trim().is_empty(),
        Part::Tag(_) => true,
    })
}

fn tag(html: &str) -> Option<(Tag<'_>, &str)> {
    let inside = html.strip_prefix('<')?;
    let (closes, inside) = match inside.strip_prefix('/') {
        Some(inside) => (true, inside),
        None => (false, inside),
    };
    if !inside.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let name = inside
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .unwrap_or(inside.len());
    // A `>` between quotes is part of an attribute.
    let mut quote = None;
    let end = inside
        .bytes()
        .take(LONGEST_TAG)
        .position(|byte| match quote {
            Some(open) => {
                if byte == open {
                    quote = None;
                }
                false
            }
            None => {
                if matches!(byte, b'"' | b'\'') {
                    quote = Some(byte);
                }
                byte == b'>'
            }
        })?;
    let tag = Tag {
        name: inside[..name].to_ascii_lowercase(),
        closes,
        attributes: inside[name..end].trim_end_matches('/'),
    };
    Some((tag, &inside[end + 1..]))
}

/// `text` with the characters it names, such as `&mdash;`, in place of their names.
fn unescape(text: &str) -> String {
    let mut unescaped = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        unescaped.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = name_end(rest).unwrap_or(1);
        // The markdown parser knows every name, and leaves what isn't one as it is.
        for event in Parser::new(&rest[..end]) {
            if let Event::Text(character) = event {
                unescaped.push_str(&character);
            }
        }
        rest = &rest[end..];
    }
    unescaped.push_str(rest);
    unescaped
}

/// Where the character's name that `text` may start with ends, after its `;`.
fn name_end(text: &str) -> Option<usize> {
    /// Longer than any name, so text with many `&` isn't read over and over.
    const LONGEST: usize = 40;
    let bytes = text.as_bytes();
    let name = bytes.iter().skip(1).take(LONGEST);
    let length = name
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'#')
        .count();
    (length > 0 && bytes.get(1 + length) == Some(&b';')).then_some(length + 2)
}
