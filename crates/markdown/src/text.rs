//! Text with its styles and links laid over it.

use std::ops::Range;

use crate::Block;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    /// The parts that aren't plain, in order and apart.
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
    pub link: Option<Link>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub strong: bool,
    pub emphasis: bool,
    pub struck: bool,
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// A page or a mail address. In a file, it can also be the path of another one or a `#heading`.
    Address(String),
    /// Another issue or pull request in the same repository.
    Reference(u64),
}

impl Link {
    /// `address` as a link, unless it's somewhere only a web page could go, or a program to run.
    pub(crate) fn to(address: &str) -> Option<Self> {
        let scheme = address.split_once(':')?.0.to_ascii_lowercase();
        ["https", "http", "mailto"]
            .contains(&scheme.as_str())
            .then(|| Self::Address(address.into()))
    }

    /// The same for a file, which can lead to others beside it, as `docs/design.md` does.
    pub(crate) fn in_file(address: &str) -> Option<Self> {
        let first = address.split(['/', '?', '#']).next()?;
        let has_host = address.starts_with("//");
        match first.contains(':') || has_host || address.is_empty() {
            true => Self::to(address),
            false => Some(Self::Address(address.into())),
        }
    }
}

impl Text {
    /// `text` with only its code read as Markdown, for text such as an error from Git, where a `*`
    /// or a `#` is only itself. Old programs quote `` `like this' ``, which isn't code.
    pub fn with_code(text: &str) -> Self {
        let code = Style {
            code: true,
            ..Style::default()
        };
        let mut read = Self::default();
        let mut at = 0;
        let mut from = 0;
        while let Some(open) = text[from..].find('`').map(|open| from + open) {
            from = open + 1;
            let Some(close) = text[from..].find('`').map(|close| from + close) else {
                break;
            };
            let within = &text[from..close];
            let joined = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '`');
            let is_code = !within.is_empty()
                && within.trim() == within
                && !within.contains('\n')
                && !joined(text[..open].chars().next_back())
                && !joined(text[close + 1..].chars().next());
            if is_code {
                read.push(&text[at..open], Style::default(), None);
                read.push(within, code, None);
                from = close + 1;
                at = from;
            }
        }
        read.push(&text[at..], Style::default(), None);
        read
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// It as a block, when it says something.
    pub(crate) fn into_paragraph(self) -> Option<Block> {
        (!self.is_empty()).then_some(Block::Paragraph(self))
    }

    pub(crate) fn push(&mut self, text: &str, style: Style, link: Option<&Link>) {
        let start = self.text.len();
        self.text.push_str(text);
        push_span(
            &mut self.spans,
            Span {
                range: start..self.text.len(),
                style,
                link: link.cloned(),
            },
        );
    }

    pub(crate) fn append(&mut self, other: &Text) {
        let start = self.text.len();
        self.text.push_str(&other.text);
        self.spans.extend(other.spans.iter().map(|span| Span {
            range: start + span.range.start..start + span.range.end,
            ..span.clone()
        }));
    }

    /// The same, all of it strong.
    pub(crate) fn strengthened(self) -> Self {
        let strong = |style| Style {
            strong: true,
            ..style
        };
        let mut all = Self::default();
        let mut at = 0;
        for span in &self.spans {
            let plain = &self.text[at..span.range.start];
            all.push(plain, strong(Style::default()), None);
            let text = &self.text[span.range.clone()];
            all.push(text, strong(span.style), span.link.as_ref());
            at = span.range.end;
        }
        all.push(&self.text[at..], strong(Style::default()), None);
        all
    }

    pub(crate) fn trimmed(self) -> Self {
        let start = self.text.len() - self.text.trim_start().len();
        let end = start + self.text.trim().len();
        self.cut(start..end)
    }

    pub(crate) fn cut(mut self, to: Range<usize>) -> Self {
        if to == (0..self.text.len()) {
            return self;
        }
        self.spans.retain_mut(|span| {
            let range = span.range.start.max(to.start)..span.range.end.min(to.end);
            let kept = !range.is_empty();
            if kept {
                span.range = range.start - to.start..range.end - to.start;
            }
            kept
        });
        self.text = self.text[to].to_string();
        self
    }
}

/// Adds `span` after the others, joined to the last one when they're alike, unless it's plain.
fn push_span(spans: &mut Vec<Span>, span: Span) {
    if span.range.is_empty() || (span.style == Style::default() && span.link.is_none()) {
        return;
    }
    match spans.last_mut() {
        Some(last)
            if last.range.end == span.range.start
                && last.style == span.style
                && last.link == span.link =>
        {
            last.range.end = span.range.end;
        }
        _ => spans.push(span),
    }
}

#[cfg(test)]
mod tests;
