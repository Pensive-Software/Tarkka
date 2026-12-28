//! The form that sends the person's review of a pull request, over the page, and the button that
//! opens it.

use std::time::Duration;

use components::{Button, Editing, ReviewForm, Tone};
use gpui::{
    AnyElement, App, Context, Entity, Focusable, Pixels, Subscription, Task, Window, div,
    prelude::*,
};
use model::{DraftReview, ForgeRepository, NewReview, PendingComment, ReviewSent, Verdict};
use theme::{Dp, dp};

use super::{
    Dismiss, ReadingView, SendReview, WriteComment, WriteReview,
    comments::Status,
    loading::Loading,
    new_commits::{show_label, who_pushed},
    pull_request::Reader,
    saving::refusal,
};
use crate::{
    change_after, review_mark,
    shortcut::shortcut,
    text_input::{Changed, TextInput},
    view_callback, view_callback_with,
};

const SENT_FOR: Duration = Duration::from_secs(3);
/// At least this much of the page shows around it.
const MARGIN: Dp = dp(8.);

#[derive(Default)]
pub(super) struct Reviewing {
    form: Option<Form>,
    /// Set for a moment after it was sent.
    sent: Option<Task<()>>,
}

struct Form {
    summary: Entity<TextInput>,
    _typed: Subscription,
}

impl Reviewing {
    pub fn is_open(&self) -> bool {
        self.form.is_some()
    }
}

impl ReadingView {
    pub(super) fn write_review(
        &mut self,
        _: &WriteReview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let done = matches!(self.loading, Loading::Done { .. });
        let Some(reader) = self.reader.as_ref().filter(|_| done) else {
            return cx.propagate();
        };
        let forge = reader.forge.clone();
        if self.reviewing.form.is_none() {
            self.keys_open = false;
            self.close_list_over_page(window, cx);
            self.close_comments(false, window, cx);
            let summary = cx.new(|cx| {
                let mut input = TextInput::area(ReviewForm::ROWS..=ReviewForm::ROWS, cx);
                input.set_placeholder("Summary, if you want one", cx);
                input.set_text(forge.read(cx).review().written.text.clone(), cx);
                input
            });
            let typed = cx.subscribe(&summary, |this, summary, _: &Changed, cx| {
                let text = summary.read(cx).text().to_string();
                this.change_review(|review| review.text = text, cx);
            });
            self.reviewing.form = Some(Form {
                summary,
                _typed: typed,
            });
            // Finds newer commits to tell of. When that fails, sending does too and says why.
            forge.update(cx, |forge, cx| forge.read(cx)).detach();
        }
        if let Some(form) = &self.reviewing.form {
            window.focus(&form.summary.focus_handle(cx), cx);
        }
        cx.notify();
    }

    pub(super) fn change_review(
        &self,
        change: impl FnOnce(&mut NewReview),
        cx: &mut Context<Self>,
    ) {
        if let Some(reader) = &self.reader {
            (reader.forge).update(cx, |forge, cx| forge.write_review(change, cx));
        }
    }

    /// What's written stays.
    pub(super) fn close_review(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = self.reviewing.form.take() {
            self.put_away = Some(form.summary.focus_handle(cx));
            cx.notify();
        }
    }

    pub(super) fn send_review(&mut self, _: &SendReview, _: &mut Window, cx: &mut Context<Self>) {
        if self.reviewing.is_open() && self.editing(cx).is_some() {
            return;
        }
        match self.reader.as_ref().filter(|_| self.reviewing.is_open()) {
            Some(Reader { forge, commits, .. }) => {
                let commit = commits.head.clone();
                forge.update(cx, |forge, cx| forge.send_review(commit, cx));
            }
            None => cx.propagate(),
        }
    }

    /// The comment or reply of the review that the person is still changing. It would go out with its
    /// old words, and the new ones would become a second comment.
    fn editing(&self, cx: &App) -> Option<Editing> {
        let comment = self.writing.as_ref().and_then(|writing| writing.was());
        let comment = comment.map(|_| Editing::Comment);
        comment.or_else(|| self.edited_reply(cx).map(|_| Editing::Reply))
    }

    fn go_to_edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (self.editing(cx), self.edited_reply(cx)) {
            (Some(Editing::Reply), Some(thread)) => {
                self.close_comments(false, window, cx);
                self.start_reply(thread, window, cx);
            }
            _ => self.write_comment(&WriteComment, window, cx),
        }
    }

    /// Keeps the form open for what was written since.
    pub(super) fn review_sent(&mut self, _: &ReviewSent, cx: &mut Context<Self>) {
        let review = (self.reader.as_ref()).map(|reader| &reader.forge.read(cx).review().written);
        if review.is_some_and(|written| written.text.trim().is_empty()) {
            self.close_review(cx);
        }
        let done = |view: &mut Self| view.reviewing.sent = None;
        self.reviewing.sent = Some(change_after(SENT_FOR, done, cx));
        cx.notify();
    }

    /// Has the form show what's written in another window.
    pub(super) fn show_review(&mut self, cx: &mut Context<Self>) {
        let (Some(reader), Some(form)) = (&self.reader, &self.reviewing.form) else {
            return;
        };
        let text = &reader.forge.read(cx).review().written.text;
        if form.summary.read(cx).text() != text {
            let text = text.clone();
            (form.summary).update(cx, |summary, cx| summary.set_text(text, cx));
        }
    }

    /// `None` until everything about the pull request is read.
    pub(super) fn review_button(&self, window: &Window, cx: &Context<Self>) -> Option<Button> {
        let done = matches!(self.loading, Loading::Done { .. });
        let forge = self.reader.as_ref().filter(|_| done)?.forge.read(cx);
        forge.known().full()?;
        let review = forge.review();
        let folds = self.folds_list(window);
        let button = |label: &str, short: &str| {
            let label = if folds { short } else { label };
            Button::new("review", label.to_string())
        };
        let button = if self.reviewing.sent.is_some() {
            button("Review sent", "Sent").outcome(Tone::Success)
        } else if self.reviewing.is_open() || (!review.sending && review.failed.is_none()) {
            let label = match forge.waiting() {
                0 => "Review".into(),
                count => format!("Review {count}"),
            };
            let keys = shortcut(&WriteReview, cx).filter(|_| !folds);
            button(&label, &label).when_some(keys, Button::shortcut)
        } else if review.sending {
            button("Sending", "Sending").busy(true)
        } else {
            button("Review not sent", "Not sent").outcome(Tone::Error)
        };
        Some(
            button.on_click(view_callback(cx, |this: &mut Self, window, cx| match this
                .reviewing
                .is_open()
            {
                true => this.close_review(cx),
                false => this.write_review(&WriteReview, window, cx),
            })),
        )
    }

    pub(super) fn review_form(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let summary = self.reviewing.form.as_ref()?.summary.clone();
        let (reader, page) = (self.reader.as_ref()?, self.bounds.get()?);
        let forge = reader.forge.read(cx);
        let (pull, review) = (forge.known().pull(), forge.review());
        let around = (MARGIN * 2.).to_pixels(window.rem_size());
        let room = page.size.map(|side| (side - around).max(Pixels::ZERO));
        let focused = summary.focus_handle(cx).is_focused(window);
        let mark = review_mark::mark(review.written.verdict);
        let new = self.new_commits(cx);
        let pushed = new.map(|new| (who_pushed(&new), show_label(&new)));
        let failed = review.failed.as_ref();
        let comments = forge.pending().count();
        let is_unsaved = |comment: &&PendingComment| comment.failed.is_some();
        let unsaved_comments = forge.pending().filter(is_unsaved).count();
        // "Show" opens a part of the comments list. A reply is listed with the thread it answers, not
        // with the unsent comments, so a review that has only replies opens the threads.
        let part = match comments {
            0 => Status::OnForge,
            _ => Status::Unsent,
        };
        let form = ReviewForm::new("review-form", pull.number, mark, summary, room)
            .own(forge.takes_only_comments())
            .needs_words(forge.review_needs_words())
            .focused(focused)
            .sending(review.sending)
            .comments(comments, unsaved_comments)
            .replies(
                forge.waiting() - comments,
                forge.failed_comments() - unsaved_comments,
            )
            .editing(self.editing(cx))
            .pushed(pushed)
            .failed(failed.map(|error| not_sent(error, review, forge.repository())))
            .keys(shortcut(&Dismiss, cx), shortcut(&SendReview, cx))
            .on_verdict(view_callback_with(cx, |this: &mut Self, mark, _, cx| {
                let verdicts = [
                    Verdict::Commented,
                    Verdict::Approved,
                    Verdict::ChangesRequested,
                ];
                let verdict = verdicts
                    .into_iter()
                    .find(|it| review_mark::mark(*it) == mark);
                if let Some(verdict) = verdict {
                    this.change_review(|review| review.verdict = verdict, cx);
                }
            }))
            .on_show_comments(view_callback(cx, move |this: &mut Self, _, cx| {
                this.open_comments(part, cx)
            }))
            .on_save(view_callback(cx, |this: &mut Self, _, cx| {
                if let Some(reader) = &this.reader {
                    (reader.forge).update(cx, |forge, cx| forge.try_failed_again(cx));
                }
            }))
            .on_show_commits(view_callback(cx, |this: &mut Self, _, cx| {
                this.show_commits(cx)
            }))
            .on_edit(view_callback(cx, |this: &mut Self, window, cx| {
                this.go_to_edited(window, cx)
            }))
            .on_cancel(view_callback(cx, |this: &mut Self, _, cx| {
                this.close_review(cx)
            }))
            .on_send(view_callback(cx, |this: &mut Self, window, cx| {
                this.send_review(&SendReview, window, cx)
            }));
        let form = div().absolute().top_1().right_2().child(form);
        Some(form.into_any_element())
    }
}

fn not_sent(error: &anyhow::Error, review: &DraftReview, repository: &ForgeRepository) -> String {
    let refused = refusal(error, repository);
    let (why, advice) =
        refused.unwrap_or_else(|| (format!("GitHub didn't take this: {error:#}").into(), None));
    if review.may_have_arrived() {
        return format!("{why}, so this may be sent already. Trying again checks that first.");
    }
    let advice = advice.map(|advice| format!(" {advice}"));
    format!("{why}. Nothing was sent.{}", advice.unwrap_or_default())
}

#[cfg(test)]
mod tests;
