//! Text with its styles and links laid over it.

use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub text: String,
    /// The parts that aren't plain, in order and apart.
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// The bytes it covers.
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
    /// A page or a mail address.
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
}

impl Text {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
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

    /// The same, without the space around it.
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
