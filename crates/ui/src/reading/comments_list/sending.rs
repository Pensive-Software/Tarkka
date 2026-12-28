//! Copies the ticked comments for an agent, and discards them where nothing else takes them.

use std::fmt::Display;

use components::COPIED_FOR;
use gpui::{ClipboardItem, Context, Window};
use model::ReviewPlace;

use super::{
    super::{
        ReadingView,
        comments::{Comment, CommentId},
        dropped::What,
        prompt::{Asked, prompt},
        snippet::{diff_text, numbers, snippet},
    },
    Copying, Reveal,
};
use crate::change_after;

impl ReadingView {
    pub(super) fn prompt_for(&self, comments: &[&Comment]) -> String {
        let asked: Vec<_> = comments
            .iter()
            .map(|comment| {
                let rows = self.comment_rows(comment);
                let texts = comment
                    .file
                    .and_then(|file| self.files[file].texts.as_ref());
                let diff = match (&comment.thread.place, rows.clone().zip(texts)) {
                    (ReviewPlace::Outdated(diff), _) => diff.clone(),
                    (_, Some((rows, texts))) => diff_text(&snippet(&self.lines, rows), texts),
                    _ => String::new(),
                };
                Asked {
                    path: comment.thread.path.to_string_lossy().into_owned(),
                    lines: rows.and_then(|rows| numbers(&self.lines, rows)),
                    place: &comment.thread.place,
                    diff,
                    comments: &comment.thread.comments,
                }
            })
            .collect();
        prompt(&self.subject, self.lists_sent(), None, &asked)
    }

    /// Not on a pull request, whose comments end up in its review.
    fn copying_discards(&self) -> bool {
        self.subject.number().is_none()
    }

    /// `what` is a count, or "this".
    pub(super) fn copy_label(&self, what: impl Display) -> String {
        match self.copying_discards() {
            true => format!("Copy and discard {what}"),
            false => format!("Copy {what} as prompt"),
        }
    }

    pub(in crate::reading) fn copy(
        &mut self,
        what: Copying,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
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
        let text = self.prompt_for(&comments);
        let ids: Vec<_> = comments.iter().map(|comment| comment.id).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        if self.copying_discards() {
            self.discard_copied(&ids, window, cx);
        }
        let done = change_after(
            COPIED_FOR,
            |view: &mut Self| view.comment_list.copied = None,
            cx,
        );
        self.comment_list.copied = Some((what, done));
        cx.notify();
    }

    /// Closes the list once it's empty.
    fn discard_copied(&mut self, ids: &[CommentId], window: &Window, cx: &mut Context<Self>) {
        let note = match ids.len() {
            1 => "It's on your clipboard as a prompt",
            _ => "They're on your clipboard as one prompt",
        };
        let copied = What::Copied(self.take_off(ids));
        self.offer_back_noting(copied, note.into(), cx);
        if self.listed().is_empty() {
            return self.close_comments(true, window, cx);
        }
        let list = &mut self.comment_list;
        list.chosen = list.chosen.filter(|id| !ids.contains(id));
    }

    /// Shows what the ticked comments would be copied as in place of the list, or the list again.
    pub(in crate::reading) fn show_prompt(&mut self, cx: &mut Context<Self>) {
        let list = &mut self.comment_list;
        list.prompt_open = !list.prompt_open;
        if list.chosen.is_some() {
            list.reveal = Reveal::Start;
        }
        cx.notify();
    }
}
