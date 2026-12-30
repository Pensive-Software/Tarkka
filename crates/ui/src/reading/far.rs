//! Comments on lines too far from a change for the forge to take, which go on the whole file with
//! those lines quoted in them.

use std::{iter, path::Path};

use gpui::{App, Context};
use model::ReviewPlace;

use super::{
    ReadingView,
    comments::{Code, CommentId},
    lines::{Lines, PageRow},
    picking::Pick,
    snippet::line_numbers,
    writing::Draft,
};

/// Whether the line in `row` is changed or at most `reach` lines from one that is.
fn is_near(lines: &Lines, row: usize, reach: usize) -> bool {
    fn reaches<'a>(rows: impl Iterator<Item = &'a PageRow>, reach: usize) -> bool {
        let rows = rows.filter(|row| !row.kind.is_under_line());
        let mut rows = rows.take_while(|row| row.line().is_some()).take(reach + 1);
        rows.any(|row| row.changed)
    }
    reaches(lines.rows[..=row].iter().rev(), reach) || reaches(lines.rows[row..].iter(), reach)
}

impl Draft {
    /// The same on its whole file, with its lines quoted.
    pub fn on_file(self) -> Self {
        let quote = self.code.as_ref().map(|code| quote(code, &self.path));
        Self {
            text: quote.into_iter().chain([self.text]).collect(),
            place: ReviewPlace::File,
            code: None,
            is_far: false,
            ..self
        }
    }
}

impl ReadingView {
    /// Whether a comment on these lines has to go on the whole file. It never does where no forge
    /// takes it.
    pub(super) fn is_far(&self, pick: Pick, cx: &App) -> bool {
        let (Some(pull_request), Some(rows)) = (&self.pull_request, self.pick_rows(pick)) else {
            return false;
        };
        let reach = pull_request.forge.read(cx).comment_reach();
        let is_near = |row| is_near(&self.lines, row, reach);
        !(is_near(*rows.start()) && is_near(*rows.end()))
    }

    /// Moves a comment that the forge didn't take where it was to its whole file.
    pub(super) fn add_to_file(&mut self, id: CommentId, cx: &mut Context<Self>) {
        let Some(comment) = self.comments.remove(id) else {
            return;
        };
        let quote = match (&comment.thread.place, &comment.code) {
            (ReviewPlace::Outdated(diff), _) => block("Old code", diff, "diff"),
            (_, Some(code)) => quote(code, &comment.thread.path),
            _ => String::new(),
        };
        let (file, text) = (comment.file, quote + &comment.text());
        self.comments
            .rewrite(comment, file, ReviewPlace::File, None, text);
        self.save(id, true, cx);
        self.lay_out();
        cx.notify();
    }
}

/// The lines in Markdown, with what they're called, for above what's said about them.
fn quote(code: &Code, path: &Path) -> String {
    let numbers = line_numbers(code.lines.iter().copied());
    let diff: Vec<_> = code.diff.lines().collect();
    // What's before them is only there for context.
    let own = &diff[diff.len().saturating_sub(code.lines.len())..];
    let shows = |line: &&&str| numbers.is_none() || !line.starts_with('-');
    let own: Vec<_> = own.iter().filter(shows).map(|line| &line[1..]).collect();
    let (one, several) = match numbers {
        Some(numbers) => (format!("Line {numbers}"), format!("Lines {numbers}")),
        None => ("Removed line".into(), "Removed lines".into()),
    };
    match own[..] {
        [line] if line.trim().is_empty() => format!("{one}\n\n"),
        [line] => {
            let (line, ticks) = (line.trim(), ticks(line, 1));
            let gap = match line.starts_with('`') || line.ends_with('`') {
                true => " ",
                false => "",
            };
            format!("{one} {ticks}{gap}{line}{gap}{ticks}\n\n")
        }
        _ => {
            let language = path.extension().unwrap_or_default().to_string_lossy();
            block(&several, &own.join("\n"), &language)
        }
    }
}

fn block(title: &str, code: &str, language: &str) -> String {
    let ticks = ticks(code, 3);
    format!("{title}\n\n{ticks}{language}\n{code}\n{ticks}\n\n")
}

/// Enough of them, and `least` or more, to go around `code`.
fn ticks(code: &str, least: usize) -> String {
    let runs = code.split(|it| it != '`').map(str::len);
    let longest = runs.max().unwrap_or_default();
    iter::repeat_n('`', least.max(longest + usize::from(longest > 0))).collect()
}

#[cfg(test)]
mod tests;
