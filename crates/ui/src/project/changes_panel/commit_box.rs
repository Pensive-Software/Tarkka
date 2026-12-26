//! The commit box: the message, the Commit button, and committing or amending from it.

use std::{ops::RangeInclusive, path::PathBuf};

use components::{Button, ButtonStyle};
use gpui::{
    AvailableSpace, Context, Focusable as _, SharedString, Window, container_query, div, prelude::*,
};
use model::{Changes, Notice};
use theme::{ActiveTheme, Dp, Typeset, dp};

use super::{ChangesEvent, ChangesPanel, unsaved::Taking};
use crate::{
    project::{CommitStaged, Control, wording::Wording},
    shortcut::shortcut,
};

/// The fewest rows the message box is tall, and the most it grows to with the message.
pub(super) const ROWS: RangeInclusive<usize> = 2..=6;
const COMMIT_HEIGHT: Dp = dp(28.);

impl ChangesPanel {
    /// With nothing staged or no message, the button says so instead, and a pushed commit being
    /// amended warns first.
    pub(crate) fn commit_staged(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.worktree.is_running(Control::Commit, cx) {
            return;
        }
        let amending = self.amending(cx);
        let changes = self.worktree.changes(cx);
        if changes.can_finish() {
            return self.finish(true, window, cx);
        }
        if amending.is_none() && !changes.offers_commit() {
            return self.hint_on_commit(
                match changes.conflicted_count() {
                    0 => "Stage a file to commit",
                    _ => "Resolve the conflicts first",
                },
                cx,
            );
        }
        if self.message.read(cx).text().to_string().trim().is_empty() {
            window.focus(&self.message.focus_handle(cx), cx);
            return self.hint_on_commit("Write a commit message first", cx);
        }
        // A commit in place of the amend asked for would add one under the old one's title.
        let amended = amending.as_ref().map(|commit| commit.sha.clone());
        let trusted = self.worktree.trusted_or_ask(cx, move |this, window, cx| {
            if this.amending(cx).map(|commit| commit.sha) == amended {
                this.commit_staged(window, cx)
            }
        });
        if !trusted {
            return;
        }
        if let Some(commit) = amending {
            return self.amend_typed(&commit, window, cx);
        }
        self.take(Taking::Commit, window, cx);
    }

    pub(super) fn commit_now(&mut self, unsaved: Vec<PathBuf>, cx: &mut Context<Self>) {
        let message = self.message.read(cx).text().to_string();
        self.run_git(
            Control::Commit,
            |projects, worktree, cx| projects.commit(worktree, message, unsaved, cx),
            |this, (), cx| this.committed(cx),
            cx,
        );
    }

    fn hint_on_commit(&self, hint: &'static str, cx: &mut Context<Self>) {
        self.show_notice(Control::Commit, Notice::hint(hint), cx);
        cx.emit(ChangesEvent::Answered);
    }

    pub(super) fn committed(&mut self, cx: &mut Context<Self>) {
        self.message
            .update(cx, |message, cx| message.set_text("", cx));
        cx.emit(ChangesEvent::UncommittedTaken);
    }

    pub(crate) fn focus_message(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.message.focus_handle(cx), cx);
    }

    pub(super) fn commit_box(&self, changes: &Changes, cx: &mut Context<Self>) -> impl IntoElement {
        let amending = self.amending(cx);
        let amending_line = amending
            .as_ref()
            .map(|commit| self.amending_line(commit, cx));
        let colors = &cx.theme().colors;
        let density = cx.density();
        let staged = changes.staged_count();
        let committing = self.worktree.is_running(Control::Commit, cx);
        let unfinished = (changes.in_progress.as_ref()).filter(|it| it.joining().is_some());
        let unfinished = unfinished.map(Wording::of);
        let label = match (unfinished, staged) {
            (Some(wording), _) if committing => wording.finishing.to_string(),
            (Some(wording), _) => wording.finish.to_string(),
            _ if committing && amending.is_some() => "Amending…".to_string(),
            _ if committing => "Committing…".to_string(),
            (_, 0) if amending.is_some() => "Amend message".to_string(),
            (_, 1) if amending.is_some() => "Amend with 1 file".to_string(),
            (_, staged) if amending.is_some() => format!("Amend with {staged} files"),
            (_, 0) => "Nothing staged".to_string(),
            (_, 1) => "Commit 1 file".to_string(),
            (_, staged) => format!("Commit {staged} files"),
        };
        let shown = self.notice_on(Control::Commit, cx).is_some();
        let ready = changes.offers_commit() || changes.can_finish();
        let enabled = ready || amending.is_some() || committing || shown;
        div()
            .flex()
            .flex_col()
            .min_h_0()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(colors.border_subtle)
            .children(amending_line)
            .child(
                div()
                    .debug_selector(|| format!("commit-message:{}", self.message.read(cx).text()))
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .px_2()
                    .pt_1p5()
                    .pb_1()
                    .rounded(density.radius_md)
                    .border_1()
                    .border_color(colors.border_subtle)
                    .typeset(density.body)
                    // Continuing a rebase keeps the commit's own message, so there's none to type.
                    .map(|message| match changes.rebasing() {
                        Some(rebasing) => message.text_color(colors.text_muted).child(
                            div()
                                .h(density.body.line_height * *ROWS.start() as f32)
                                .overflow_hidden()
                                .child(rebasing.message.clone()),
                        ),
                        None => message
                            .bg(colors.surface_raised)
                            .text_color(colors.text_strong)
                            .child(self.message.clone()),
                    }),
            )
            .child(self.commit_button(label.into(), enabled, committing, cx))
    }

    /// The Commit button on the right, saying `rest` unless how its last use went shows on it.
    /// When that doesn't fit, it goes without its shortcut, and then says `rest` anyway, since the
    /// tooltip says how it went.
    fn commit_button(
        &self,
        rest: SharedString,
        enabled: bool,
        committing: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let says = self.result_label(Control::Commit, rest.clone(), cx);
        let tone = self.notice.read(cx).tone(Control::Commit);
        let button = move |id: SharedString, label: SharedString, keys: Option<SharedString>| {
            Button::new(id, label)
                .outcome(tone)
                .style(ButtonStyle::Outline)
                .when_some(keys, Button::shortcut)
                .disabled(!enabled)
                .busy(committing)
                .on_click(|window: &mut Window, cx| {
                    window.dispatch_action(Box::new(CommitStaged), cx)
                })
        };
        let labels = [(says.clone(), shortcut(&CommitStaged, cx)), (says, None)];
        let panel = cx.entity();
        container_query(move |room, window, cx| {
            let fits = |(label, keys): &(SharedString, Option<SharedString>)| {
                // Its label is its id, so it's as wide as it ends up while the one drawn eases.
                let mut measured =
                    button(label.clone(), label.clone(), keys.clone()).into_any_element();
                let needs = measured.layout_as_root(AvailableSpace::min_size(), window, cx);
                needs.width <= room.width
            };
            let (label, keys) = labels.into_iter().find(fits).unwrap_or((rest, None));
            let button = button("commit".into(), label, keys);
            let button = panel.update(cx, |this, cx| {
                this.with_notice(Control::Commit, button, cx)
                    .into_any_element()
            });
            div()
                .flex()
                .justify_end()
                .size_full()
                // Taking the focus from the editor would have Auto save the file, and the commit
                // would leave out those edits, saved but not staged.
                .on_any_mouse_down(|_, window, _| window.prevent_default())
                .child(button)
        })
        .h(COMMIT_HEIGHT)
        .flex_none()
    }
}
