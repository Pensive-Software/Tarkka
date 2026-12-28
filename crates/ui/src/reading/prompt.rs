//! What an agent is asked when comments are copied for one: what to do, then the review's summary,
//! then each comment under its file, its lines and their code.

use model::{ReviewComment, ReviewPlace, UnsentComment};

use super::{Subject, snippet::line_numbers};

/// A comment and the code it's on.
pub(super) struct Asked<'a> {
    pub path: String,
    /// Which lines, such as "53-55", or `None` when they're gone or it's on the whole file.
    pub lines: Option<String>,
    pub place: &'a ReviewPlace,
    pub diff: String,
    pub comments: &'a [ReviewComment],
}

impl<'a> Asked<'a> {
    /// About a comment whose page may be closed.
    pub fn of(unsent: &'a UnsentComment) -> Self {
        let code = unsent.code.as_ref();
        let diff = match &unsent.thread.place {
            ReviewPlace::Outdated(diff) => diff.clone(),
            _ => code.map(|code| code.diff.clone()).unwrap_or_default(),
        };
        Self {
            path: unsent.thread.path.to_string_lossy().into_owned(),
            lines: match (code, &unsent.thread.place) {
                (Some(code), _) => line_numbers(code.lines.iter().copied()),
                // The code is only kept for comments. A reply still has its thread's line numbers.
                (None, ReviewPlace::Lines { first, last }) => {
                    let first = (first != last).then_some(*first);
                    line_numbers(first.into_iter().chain([*last]))
                }
                _ => None,
            },
            place: &unsent.thread.place,
            diff,
            comments: &unsent.thread.comments,
        }
    }
}

/// Asks an agent to address `asked`, which are your own or, when `others`, said by the people
/// it names. `summary` is what a review says apart from its comments.
pub(super) fn prompt(
    subject: &Subject,
    others: bool,
    summary: Option<&str>,
    asked: &[Asked],
) -> String {
    let whose = if others { "the" } else { "my" };
    let review = match summary {
        Some(_) => "review of",
        None => "review comments on",
    };
    let ask = format!("Address {whose} {review} {}.", subject.in_prompt());
    let comments = asked.iter().map(|asked| {
        let place = match (asked.place, &asked.lines) {
            (ReviewPlace::Outdated(_), _) => " (this code has changed since)".to_string(),
            (ReviewPlace::File, _) => " (the whole file)".to_string(),
            (ReviewPlace::Lines { .. }, Some(lines)) => format!(":{lines}"),
            (ReviewPlace::Lines { .. }, None) => " (removed lines)".to_string(),
        };
        let said = asked.comments.iter().map(|comment| match others {
            true => format!("{}: {}", comment.author, comment.text),
            false => comment.text.clone(),
        });
        let said = said.collect::<Vec<_>>().join("\n");
        format!("{}{place}\n{}\n\n{said}", asked.path, asked.diff)
    });
    let summary = summary.map(str::to_string).into_iter();
    let parts: Vec<_> = summary.chain(comments).collect();
    format!("{ask}\n\n{}", parts.join("\n\n---\n\n"))
}

#[cfg(test)]
mod tests;
