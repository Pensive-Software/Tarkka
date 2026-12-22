//! What an agent is asked when comments are copied for one: what to do, then each comment under
//! its file, its lines and their code.

use model::ReviewComment;

use super::Subject;

/// A comment and the code it's on.
pub(super) struct Asked<'a> {
    pub path: String,
    /// Which lines, such as "53-55", or `None` when they're gone.
    pub lines: Option<String>,
    /// Whether the code has changed since.
    pub outdated: bool,
    pub diff: String,
    pub comments: &'a [ReviewComment],
}

/// Asks an agent to address `asked`, which are your own or, when `others`, said by the people
/// it names.
pub(super) fn prompt(subject: &Subject, others: bool, asked: &[Asked]) -> String {
    let whose = if others { "the" } else { "my" };
    let ask = format!(
        "Address {whose} review comments on {}.",
        subject.in_prompt()
    );
    let comments = asked.iter().map(|asked| {
        let place = match (&asked.lines, asked.outdated) {
            (_, true) => " (this code has changed since)".to_string(),
            (Some(lines), false) => format!(":{lines}"),
            (None, false) => " (removed lines)".to_string(),
        };
        let said = asked.comments.iter().map(|comment| match others {
            true => format!("{}: {}", comment.author, comment.text),
            false => comment.text.clone(),
        });
        let said = said.collect::<Vec<_>>().join("\n");
        format!("{}{place}\n{}\n\n{said}", asked.path, asked.diff)
    });
    format!(
        "{ask}\n\n{}",
        comments.collect::<Vec<_>>().join("\n\n---\n\n")
    )
}

#[cfg(test)]
mod tests;
