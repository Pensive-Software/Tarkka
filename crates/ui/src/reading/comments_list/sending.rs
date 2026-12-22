//! Sends the ticked comments to the pull request, or copies them for an agent.

use std::time::Duration;

use gpui::{App, ClipboardItem, Context};
use model::ReviewPlace;

use super::{
    super::{
        ReadingView, SendComments,
        comments::{Comment, CommentId},
        prompt::{Asked, prompt},
        snippet::{diff_text, numbers, snippet},
    },
    Copying,
};
use crate::clear_after;

/// How long a button says it copied.
const COPIED: Duration = Duration::from_millis(1500);

impl ReadingView {
    pub(super) fn send(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<_> = self.included().iter().map(|comment| comment.id).collect();
        if !ids.is_empty() {
            cx.emit(SendComments(ids));
        }
    }

    /// Shows comments as sent, once the forge has them.
    pub(crate) fn comments_sent(&mut self, ids: &[CommentId], cx: &mut Context<Self>) {
        for &id in ids {
            if let Some(comment) = self.comments.get_mut(id) {
                comment.unsent = false;
                comment.open = false;
            }
        }
        if self.comment_list.is_open() {
            self.open_comments(true, cx);
        }
        self.lay_out();
        cx.notify();
    }

    /// What `comments` ask of an agent.
    pub(super) fn prompt_for(&self, comments: &[&Comment], cx: &App) -> String {
        let asked: Vec<_> = comments
            .iter()
            .map(|comment| {
                let rows = self.comment_rows(comment);
                let document = comment
                    .file
                    .and_then(|file| self.files[file].file.document.as_ref());
                let diff = match (&comment.thread.place, rows.clone().zip(document)) {
                    (ReviewPlace::Outdated(diff), _) => diff.clone(),
                    (_, Some((rows, document))) => {
                        diff_text(&snippet(&self.lines, rows), document.read(cx))
                    }
                    _ => String::new(),
                };
                Asked {
                    path: comment.thread.path.to_string_lossy().into_owned(),
                    lines: rows.and_then(|rows| numbers(&self.lines, rows)),
                    outdated: comment.lines().is_none(),
                    diff,
                    comments: &comment.thread.comments,
                }
            })
            .collect();
        prompt(&self.subject, self.lists_sent(), &asked)
    }

    pub(super) fn copy(&mut self, what: Copying, cx: &mut Context<Self>) {
        let comments = match what {
            Copying::Included => self.included(),
            Copying::Open => {
                let open = self.comment_list.chosen;
                open.and_then(|id| self.comments.get(id))
                    .into_iter()
                    .collect()
            }
        };
        if comments.is_empty() {
            return;
        }
        let text = self.prompt_for(&comments, cx);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        let done = clear_after(
            COPIED,
            |view: &mut Self| view.comment_list.copied = None,
            cx,
        );
        self.comment_list.copied = Some((what, done));
        cx.notify();
    }

    /// Shows what the ticked comments would be copied as in place of the list, or the list again.
    pub(in crate::reading) fn show_prompt(&mut self, cx: &mut Context<Self>) {
        let list = &mut self.comment_list;
        list.prompt_open = !list.prompt_open;
        list.reveal = list.chosen.is_some();
        cx.notify();
    }
}
