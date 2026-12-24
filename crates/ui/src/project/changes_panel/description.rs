//! Takes the line breaks out of a commit description that are only there to wrap it, so it fills
//! whatever width it's shown at.

/// The fewest characters in the longest line of a paragraph somebody wrapped. In one with shorter
/// lines, each ends where it does on purpose.
const NARROWEST_WRAP: usize = 45;

/// What a line is by how it starts, which decides whether it can go on from the one above.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    Text,
    /// Starts something of its own that can go on in the lines under it, such as an item in a
    /// list or a trailer.
    Item,
    /// Goes on from the item above, or is code when there's none.
    Indented,
    /// Always a line of its own, such as a heading, a quote or a table's row.
    Alone,
}

/// `description` without the line breaks that wrapped it. Nothing marks which those are, so a break
/// goes only when the word after it wouldn't have fit on the line above, with the paragraph's
/// longest line standing in for the width it was wrapped at.
pub(super) fn unwrapped(description: &str) -> String {
    let lines: Vec<&str> = description.lines().collect();
    let mut shown: Vec<String> = Vec::new();
    let mut fenced = false;
    for paragraph in lines.chunk_by(|line, next| !is_blank(line) && !is_blank(next)) {
        let prose = paragraph.iter().filter(|line| is_prose(line));
        let width = prose.map(|line| length(line)).max();
        let wrapped = width >= Some(NARROWEST_WRAP);
        // The line above, and what it's part of, while that can go on.
        let mut above: Option<(&str, Line)> = None;
        for line in paragraph {
            let fence = line.trim_start().starts_with("```");
            let kind = match fenced || fence {
                true => Line::Alone,
                false => Line::of(line),
            };
            fenced ^= fence;
            let goes_on = above.filter(|(above, part)| {
                let fits = Some(length(above) + 1 + length(first_word(line))) <= width;
                wrapped && !fits && kind.goes_on_from(*part)
            });
            let part = match (goes_on, shown.last_mut()) {
                (Some((_, part)), Some(last)) => {
                    last.push(' ');
                    last.push_str(line.trim());
                    part
                }
                _ => {
                    shown.push(line.trim_end().to_string());
                    kind
                }
            };
            above = is_prose(line).then_some((*line, part));
        }
    }
    shown.join("\n")
}

impl Line {
    fn of(line: &str) -> Self {
        let first = first_word(line);
        if starts_item(line) {
            Line::Item
        } else if line.starts_with(char::is_whitespace) {
            Line::Indented
        } else if first.starts_with(['>', '|']) || first.chars().all(|mark| mark == '#') {
            Line::Alone
        } else {
            Line::Text
        }
    }

    fn goes_on_from(self, above: Line) -> bool {
        match self {
            Line::Text => matches!(above, Line::Text | Line::Item),
            Line::Indented => above == Line::Item,
            Line::Item | Line::Alone => false,
        }
    }
}

/// Whether `line` starts a list's item (`-`, `2.` or `[2]`) or is a trailer, such as
/// `Signed-off-by: Sam` or the one `git cherry-pick -x` adds.
fn starts_item(line: &str) -> bool {
    let first = first_word(line);
    let number = first.trim_matches(['[', ']', '(', ')', '.', ':']);
    let numbered = number != first && number.parse::<u32>().is_ok();
    let trailer = first == "(cherry" || first.ends_with(':') && first != line.trim();
    numbered || trailer || matches!(first, "-" | "*" | "+" | "•")
}

fn first_word(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or_default()
}

/// Whether `line` has enough words to have been wrapped. A path, or a link after "Closes", is as
/// long as it is because nothing could break it.
fn is_prose(line: &str) -> bool {
    line.split_whitespace().nth(2).is_some()
}

fn length(line: &str) -> usize {
    line.trim_end().chars().count()
}

fn is_blank(line: &str) -> bool {
    line.trim().is_empty()
}

#[cfg(test)]
mod tests;
