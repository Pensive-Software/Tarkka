//! What someone wrote in markdown, read once, with its code colored in the background.

use std::rc::Rc;

use components::{CodeLook, Colored, LineKind, SuggestedLine};
use markdown::{Code, Document};
use model::{ChangedLines, LanguageHint, LineDiff, changed_words, highlight};

use crate::{editor::local_range, syntax_role::syntax_role};

#[derive(Clone)]
pub(crate) struct Written {
    pub document: Rc<Document>,
    pub look: Rc<[CodeLook]>,
}

/// The lines a suggestion would replace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Replaced {
    /// Each with a line break after it.
    pub text: String,
    /// The number of the first.
    pub first: usize,
}

impl Written {
    pub fn new(document: Document) -> Self {
        Self {
            document: document.into(),
            look: Rc::default(),
        }
    }

    /// Shows its suggestions as changes to the lines they'd replace, or as only new lines while
    /// those aren't known. Its code has no colors until it's colored again.
    pub fn compare(&mut self, replaced: Option<&Replaced>) {
        let looks = self.document.code.iter().map(|code| CodeLook {
            lines: match replaced.filter(|_| code.is_suggestion()) {
                Some(replaced) => suggested(replaced, &code.text),
                None => Vec::new(),
            },
            ..CodeLook::default()
        });
        self.look = looks.collect();
    }

    /// Works out the colors of its code, in the background, or `None` when it has none. `path` is
    /// the file its suggestions are for.
    pub fn coloring(
        &self,
        path: Option<String>,
    ) -> Option<impl FnOnce() -> Vec<CodeLook> + Send + 'static> {
        let codes = self.document.code.clone();
        let mut looks = self.look.to_vec();
        looks.resize_with(codes.len(), CodeLook::default);
        (!codes.is_empty()).then_some(move || {
            for (code, look) in codes.iter().zip(&mut looks) {
                color(code, look, path.as_deref());
            }
            looks
        })
    }
}

fn color(code: &Code, look: &mut CodeLook, path: Option<&str>) {
    if code.is_suggestion() {
        if let Some(path) = path {
            let hint = LanguageHint::Path(path.into());
            for without in [LineKind::Added, LineKind::Removed] {
                color_lines(&mut look.lines, without, &hint);
            }
        }
    } else if let Some(name) = &code.language {
        look.colors = colored(&code.text, &LanguageHint::Name(name.clone()));
    }
}

/// Colors the lines of a suggestion as the text they make up `without` those of one kind.
fn color_lines(lines: &mut [SuggestedLine], without: LineKind, hint: &LanguageHint) {
    let mut lines: Vec<_> = lines
        .iter_mut()
        .filter(|line| line.kind != without)
        .collect();
    let text: String = lines
        .iter()
        .flat_map(|line| [line.text.as_str(), "\n"])
        .collect();
    let colors = colored(&text, hint);
    let mut start = 0;
    for line in &mut lines {
        let end = start + line.text.len();
        let first = colors.partition_point(|(range, _)| range.end <= start);
        let within = colors[first..]
            .iter()
            .take_while(|(range, _)| range.start < end);
        line.colors = within
            .filter_map(|(range, role)| Some((local_range(&line.text, start, range)?, *role)))
            .collect();
        start = end + 1;
    }
}

fn colored(text: &str, hint: &LanguageHint) -> Colored {
    highlight(text, hint)
        .iter()
        .filter_map(|span| Some((span.bytes(), syntax_role(span.role())?)))
        .collect()
}

/// `new` in place of the lines of `replaced`: the ones it takes out, puts in and keeps.
fn suggested(replaced: &Replaced, new: &str) -> Vec<SuggestedLine> {
    let new = new.replace("\r\n", "\n");
    let (old_lines, new_lines): (Vec<_>, Vec<_>) =
        (replaced.text.lines().collect(), new.lines().collect());
    let line = |kind, at: usize, text: &str, changed| SuggestedLine {
        kind,
        number: Some(replaced.first + at),
        text: text.to_string().into(),
        colors: Colored::new(),
        changed,
    };
    let mut lines = Vec::new();
    let mut kept = 0;
    let end = ChangedLines {
        old: old_lines.len()..old_lines.len(),
        new: new_lines.len()..new_lines.len(),
    };
    let diff = LineDiff::new(&replaced.text, &new);
    for ChangedLines { old, new } in diff.changes.into_iter().chain([end]) {
        let same = kept..new.start;
        lines.extend(same.map(|at| line(LineKind::Context, at, new_lines[at], Vec::new())));
        kept = new.end;
        let pairs = old.len() == new.len();
        let words: Vec<_> = old
            .clone()
            .zip(new.clone())
            .filter(|_| pairs)
            .map(|(old, new)| changed_words(old_lines[old], new_lines[new]))
            .collect();
        let (mut before, mut after): (Vec<_>, Vec<_>) = words.into_iter().unzip();
        before.resize_with(old.len(), Vec::new);
        after.resize_with(new.len(), Vec::new);
        let removed = old.zip(before);
        lines.extend(
            removed.map(|(at, changed)| line(LineKind::Removed, at, old_lines[at], changed)),
        );
        let added = new.zip(after);
        lines.extend(added.map(|(at, changed)| line(LineKind::Added, at, new_lines[at], changed)));
    }
    lines
}

#[cfg(test)]
mod tests;
