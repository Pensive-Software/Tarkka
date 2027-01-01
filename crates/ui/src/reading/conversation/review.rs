//! Where one person's review of a pull request stands, over the open comments they started
//! on its code.

use std::time::SystemTime;

use gpui::{AnyElement, Context, Pixels, SharedString, prelude::*};
use model::{PullRequest, Remark, ReviewThread, Verdict};

use super::{Piece, entry::Entry, line_comment::LineComment};
use crate::{reading::ReadingView, written::Reader};

pub(super) struct Review {
    pub entry: Entry,
    pub line_comments: Vec<LineComment>,
}

/// One for each reviewer, with the verdict that still counts, and for anyone else with an open
/// comment on the code. The oldest comes first. Takes what they show out of `remarks`.
pub(super) fn reviews(
    full: &PullRequest,
    reader: &Reader,
    remarks: &mut Vec<&Remark>,
) -> Vec<Review> {
    let mut reviews: Vec<Review> = Vec::new();
    for known in &full.pull.reviews {
        let shows = |remark: &&Remark| {
            remark.author == known.by.as_ref() && remark.verdict == Some(known.verdict)
        };
        let remark = remarks.iter().rposition(shows).map(|at| remarks.remove(at));
        let entry = match remark {
            Some(remark) => Entry::new(remark, reader),
            None => Entry::without_words(known.by.clone(), Some(known.verdict), known.at),
        };
        // Any other has nothing to show here, such as one that only replies to someone's comment.
        if remark.is_some() || started_by(&known.by, full).next().is_some() {
            reviews.push(Review {
                entry,
                line_comments: open_by(&known.by, full, reader),
            });
        }
    }
    for thread in full.threads.iter().filter(|thread| !thread.resolved) {
        let Some((person, at)) = starter(thread) else {
            continue;
        };
        if !reviews.iter().any(|review| review.entry.author == person) {
            let person = SharedString::from(person.to_string());
            reviews.push(Review {
                line_comments: open_by(&person, full, reader),
                entry: Entry::without_words(person, None::<Verdict>, at),
            });
        }
    }
    reviews.sort_by_key(|review| review.entry.at);
    reviews
}

/// Who wrote the first comment of `thread`, and when.
fn starter(thread: &ReviewThread) -> Option<(&str, SystemTime)> {
    let first = thread.comments.first()?;
    Some((&first.author, first.on_forge.as_ref()?.at))
}

fn started_by<'a>(
    person: &'a str,
    full: &'a PullRequest,
) -> impl Iterator<Item = &'a ReviewThread> {
    let threads = full.threads.iter();
    threads.filter(move |thread| starter(thread).is_some_and(|(by, _)| by == person))
}

fn open_by(person: &str, full: &PullRequest, reader: &Reader) -> Vec<LineComment> {
    let open = started_by(person, full).filter(|thread| !thread.resolved);
    open.filter_map(|thread| LineComment::new(thread, reader))
        .collect()
}

impl ReadingView {
    pub(super) fn review_card(
        &self,
        at: usize,
        review: &Review,
        width: Pixels,
        cx: &Context<Self>,
    ) -> AnyElement {
        let line_comments = review.line_comments.iter();
        self.entry_card(Piece::Review(at), &review.entry, width, cx)
            .rows(line_comments.map(|comment| self.line_comment_row(comment, cx)))
            .into_any_element()
    }
}
