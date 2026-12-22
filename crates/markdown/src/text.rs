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

    /// Lays `links` over it, which are in order and on no part that's a link already.
    pub(crate) fn link(&mut self, links: Vec<(Range<usize>, Link)>) {
        if links.is_empty() {
            return;
        }
        let mut edges: Vec<usize> = (self.spans.iter().map(|span| &span.range))
            .chain(links.iter().map(|(range, _)| range))
            .flat_map(|range| [range.start, range.end])
            .collect();
        edges.sort_unstable();
        edges.dedup();
        let mut links = links.into_iter().peekable();
        let mut before = std::mem::take(&mut self.spans).into_iter().peekable();
        for edge in edges.windows(2) {
            let range = edge[0]..edge[1];
            while links.next_if(|(link, _)| link.end <= range.start).is_some() {}
            while before
                .next_if(|span| span.range.end <= range.start)
                .is_some()
            {}
            let span = before.peek().filter(|span| span.range.start <= range.start);
            let link = links
                .peek()
                .filter(|(link, _)| link.start <= range.start)
                .map(|(_, link)| link.clone());
            push_span(
                &mut self.spans,
                Span {
                    range,
                    style: span.map(|span| span.style).unwrap_or_default(),
                    link: link.or_else(|| span.and_then(|span| span.link.clone())),
                },
            );
        }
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
