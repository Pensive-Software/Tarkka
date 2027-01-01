//! The form that sends the person's review of a pull request, over the page, and the button that
//! opens it.

use components::{Button, ButtonStyle, IconName, ReviewForm, SENT_FOR, Tone};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, Focusable, Pixels, Size, Subscription, Task, Window,
    div, prelude::*,
};
use model::{DraftReview, ForgeRepository, NewReview, ReviewSent, Verdict};
use theme::{Dp, dp};

use super::{
    Dismiss, ReadingView, Submit, WriteComment, WriteReview,
    comments::{CommentId, Status},
    loading::Loading,
    new_commits::{show_label, who_pushed},
    pull_request::PullRequestPage,
    saving::refusal,
};
use crate::{
    change_after, review_mark,
    shortcut::shortcut,
    text_input::{Changed, TextInput},
    view_callback, view_callback_with,
};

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
    pub(super) fn is_reviewing(&self) -> bool {
        let pull_request = self.pull_request.as_ref();
        pull_request.is_some_and(|it| it.reviewing.is_open())
    }

    pub(super) fn write_review(
        &mut self,
        _: &WriteReview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let done = matches!(self.loading, Loading::Done { .. });
        let Some(pull_request) = self.pull_request.as_ref().filter(|_| done) else {
            return cx.propagate();
        };
        let forge = pull_request.forge.clone();
        if !self.is_reviewing() {
            self.make_way_for_form(window, cx);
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
            if let Some(pull_request) = &mut self.pull_request {
                pull_request.reviewing.form = Some(Form {
                    summary,
                    _typed: typed,
                });
            }
            // Finds newer commits to tell of. When that fails, sending does too and says why.
            forge.update(cx, |forge, cx| forge.read(cx)).detach();
        }
        let pull_request = self.pull_request.as_ref();
        if let Some(form) = pull_request.and_then(|it| it.reviewing.form.as_ref()) {
            window.focus(&form.summary.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Closes what else is over the page.
    pub(super) fn make_way_for_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keys_open = false;
        self.close_list_over_page(window, cx);
        self.close_comments(false, window, cx);
        self.close_forms(cx);
    }

    /// Closes the review and the merge form. What's written in them stays.
    pub(super) fn close_forms(&mut self, cx: &mut Context<Self>) {
        self.close_review(cx);
        self.close_merge(cx);
    }

    pub(super) fn change_review(
        &self,
        change: impl FnOnce(&mut NewReview),
        cx: &mut Context<Self>,
    ) {
        if let Some(pull_request) = &self.pull_request {
            (pull_request.forge).update(cx, |forge, cx| forge.write_review(change, cx));
        }
    }

    /// What's written stays.
    pub(super) fn close_review(&mut self, cx: &mut Context<Self>) {
        let pull_request = self.pull_request.as_mut();
        if let Some(form) = pull_request.and_then(|it| it.reviewing.form.take()) {
            self.put_away = Some(form.summary.focus_handle(cx));
            cx.notify();
        }
    }

    pub(super) fn send_review(&self, cx: &mut Context<Self>) {
        if self.is_editing(cx) {
            return;
        }
        if let Some(PullRequestPage { forge, commits, .. }) = &self.pull_request {
            let commit = commits.head.clone();
            forge.update(cx, |forge, cx| forge.send_review(commit, cx));
        }
    }

    /// Whether a comment or reply that would go with the review is still being changed. It would go
    /// out with its old words, and the new ones would become a second comment.
    fn is_editing(&self, cx: &App) -> bool {
        let comment = (self.writing.as_ref()).is_some_and(|writing| writing.was().is_some());
        comment || self.thread_with_change(cx).is_some()
    }

    fn thread_with_change(&self, cx: &App) -> Option<CommentId> {
        let thread = self
            .pull_request
            .as_ref()?
            .forge
            .read(cx)
            .thread_with_change()?;
        Some(self.comments.on_forge(thread)?.id)
    }

    /// Keeps the form open for what was written since.
    pub(super) fn review_sent(&mut self, _: &ReviewSent, cx: &mut Context<Self>) {
        let Some(PullRequestPage {
            forge, reviewing, ..
        }) = &mut self.pull_request
        else {
            return;
        };
        let done = |view: &mut Self| {
            if let Some(pull_request) = &mut view.pull_request {
                pull_request.reviewing.sent = None;
            }
        };
        reviewing.sent = Some(change_after(SENT_FOR, done, cx));
        if forge.read(cx).review().written.text.trim().is_empty() {
            self.close_review(cx);
        }
        cx.notify();
    }

    /// Has the form show what's written in another window.
    pub(super) fn show_review(&mut self, cx: &mut Context<Self>) {
        let Some(pull_request) = &self.pull_request else {
            return;
        };
        let Some(form) = &pull_request.reviewing.form else {
            return;
        };
        let text = &pull_request.forge.read(cx).review().written.text;
        if form.summary.read(cx).text() != text {
            let text = text.clone();
            (form.summary).update(cx, |summary, cx| summary.set_text(text, cx));
        }
    }

    /// `None` until everything about the pull request is read.
    pub(super) fn review_button(&self, window: &Window, cx: &Context<Self>) -> Option<Button> {
        let done = matches!(self.loading, Loading::Done { .. });
        let PullRequestPage {
            forge, reviewing, ..
        } = self.pull_request.as_ref().filter(|_| done)?;
        let forge = forge.read(cx);
        forge.known().full()?;
        let review = forge.review();
        let folds = self.folds_list(window);
        let button = |label: &str, short: &str| {
            let label = if folds { short } else { label };
            Button::new("review", label.to_string()).style(ButtonStyle::Outline)
        };
        let button = if reviewing.sent.is_some() {
            button("Review sent", "Sent").outcome(Tone::Success)
        } else if reviewing.is_open() || (!review.sending && review.failed.is_none()) {
            button("Submit review", "")
                .icon(IconName::Send)
                .count(Some(forge.waiting()).filter(|&count| count > 0))
                .tooltip("Submit review", shortcut(&WriteReview, cx))
        } else if review.sending {
            button("Sending", "Sending").busy(true)
        } else {
            button("Review not sent", "Not sent").outcome(Tone::Error)
        };
        // Open, it takes no click: that's outside the form, which closes it.
        Some(button.when(!reviewing.is_open(), |button| {
            button.on_click(view_callback(cx, |this: &mut Self, window, cx| {
                this.write_review(&WriteReview, window, cx)
            }))
        }))
    }

    pub(super) fn review_form(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (pull_request, page) = (self.pull_request.as_ref()?, self.bounds.get()?);
        let summary = pull_request.reviewing.form.as_ref()?.summary.clone();
        let forge = pull_request.forge.read(cx);
        let (pull, review) = (forge.known().pull(), forge.review());
        let room = room_for_form(page, window);
        let focused = summary.focus_handle(cx).is_focused(window);
        let mark = review_mark::mark(review.written.verdict);
        let new = self.new_commits(cx);
        let pushed = new.map(|new| (who_pushed(&new), show_label(&new)));
        let failed = review.failed.as_ref();
        let comments = forge.pending().count();
        let failed_replies = forge.failed_replies();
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
            .comments(comments, forge.failed_comments() - failed_replies)
            .replies(forge.waiting() - comments, failed_replies)
            .editing(self.is_editing(cx))
            .pushed(pushed)
            .failed(failed.map(|error| not_sent(error, review, forge.repository())))
            .keys(shortcut(&Dismiss, cx), shortcut(&Submit, cx))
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
                if let Some(pull_request) = &this.pull_request {
                    (pull_request.forge).update(cx, |forge, cx| forge.try_failed_again(cx));
                }
            }))
            .on_show_commits(view_callback(cx, |this: &mut Self, _, cx| {
                this.show_commits(cx)
            }))
            .on_edit(view_callback(cx, |this: &mut Self, window, cx| {
                let Some(thread) = this.thread_with_change(cx) else {
                    return this.write_comment(&WriteComment, window, cx);
                };
                this.close_review(cx);
                this.start_reply(thread, window, cx);
            }))
            .on_cancel(view_callback(cx, |this: &mut Self, _, cx| {
                this.close_review(cx)
            }))
            .on_send(view_callback(cx, |this: &mut Self, _, cx| {
                this.send_review(cx)
            }));
        Some(over_page(form, cx))
    }
}

/// How large a form over `page` can be.
pub(super) fn room_for_form(page: Bounds<Pixels>, window: &Window) -> Size<Pixels> {
    let around = (MARGIN * 2.).to_pixels(window.rem_size());
    page.size.map(|side| (side - around).max(Pixels::ZERO))
}

/// A press outside it closes it.
pub(super) fn over_page(form: impl IntoElement, cx: &Context<ReadingView>) -> AnyElement {
    div()
        .absolute()
        .top_1()
        .right_2()
        .on_mouse_down_out(cx.listener(ReadingView::press_outside))
        .child(form)
        .into_any_element()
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
