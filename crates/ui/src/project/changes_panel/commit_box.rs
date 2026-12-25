//! The commit box: the message and the Commit button, and what commits from it or fills the
//! message, such as a merge that stopped on conflicts.

use std::ops::RangeInclusive;

use components::{Button, ButtonStyle};
use gpui::{
    AvailableSpace, Context, Focusable as _, SharedString, Window, container_query, div, prelude::*,
};
use model::{Changes, Merged, Notice};
use theme::{ActiveTheme, Dp, Typeset, dp};

use super::{ChangesEvent, ChangesPanel};
use crate::{
    project::{CommitStaged, Control},
    shortcut::shortcut,
};

/// The fewest rows the message box is tall, and the most it grows to with the message.
pub(super) const ROWS: RangeInclusive<usize> = 2..=6;
/// How tall the Commit button is.
const COMMIT_HEIGHT: Dp = dp(28.);

impl ChangesPanel {
    /// Commits what's staged with the message typed, then clears the message. With nothing
    /// staged or no message, the button says so instead, and a pushed commit being amended
    /// warns first.
    pub(crate) fn commit_staged(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_running(Control::Commit, cx) {
            return;
        }
        let amending = self.amending(cx);
        let changes = self.worktree.changes(cx);
        let continues = amending.is_none() && changes.can_continue_rebase();
        if amending.is_none() && !continues && !changes.offers_commit() {
            return self.hint_on_commit(
                match changes.conflicted_count() {
                    0 => "Stage a file to commit",
                    _ => "Resolve the conflicts first",
                },
                cx,
            );
        }
        let typed = self.message.read(cx).text().to_string();
        let merging = changes.merging().filter(|_| amending.is_none());
        if typed.trim().is_empty() && merging.is_none() && !continues {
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
        if continues {
            return self.continue_rebase(cx);
        }
        let message = match merging {
            Some(merging) if typed.trim().is_empty() => merging.message.to_string(),
            _ => typed,
        };
        self.run_git(
            Control::Commit,
            |projects, worktree, cx| projects.commit(worktree, message, cx),
            |this, (), cx| this.committed(cx),
            cx,
        );
    }

    /// Says `hint` on Commit in place of committing.
    fn hint_on_commit(&self, hint: &'static str, cx: &mut Context<Self>) {
        self.show_notice(Control::Commit, Notice::hint(hint), cx);
        cx.emit(ChangesEvent::Answered);
    }

    /// Clears the message once a commit took what was staged.
    pub(super) fn committed(&mut self, cx: &mut Context<Self>) {
        self.message
            .update(cx, |message, cx| message.set_text("", cx));
        cx.emit(ChangesEvent::UncommittedTaken);
    }

    /// Focuses the commit message.
    pub(crate) fn focus_message(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.message.focus_handle(cx), cx);
    }

    /// Commits the merge left to finish from the conflict screen, where the message doesn't show:
    /// with Git's, unless one was typed here for it.
    pub(crate) fn commit_merge(&mut self, cx: &mut Context<Self>) {
        let Some(merging) = self.worktree.changes(cx).merging().cloned() else {
            return;
        };
        let asked = merging.clone();
        let trusted = self.worktree.trusted_or_ask(cx, move |this, _, cx| {
            // What took its place since wasn't asked about.
            if this.worktree.changes(cx).merging() == Some(&asked) {
                this.commit_merge(cx)
            }
        });
        if !trusted {
            return;
        }
        let typed = self.message.read(cx).text().to_string();
        let for_merge = !typed.trim().is_empty() && typed != self.typed_before_merge;
        self.run_git(
            Control::Commit,
            move |projects, worktree, cx| {
                let message = match for_merge {
                    true => typed,
                    false => merging.message.to_string(),
                };
                projects.commit(worktree, message, cx)
            },
            move |this, (), cx| match for_merge {
                true => this.committed(cx),
                // What was typed there is for another commit.
                false => cx.emit(ChangesEvent::UncommittedTaken),
            },
            cx,
        );
    }

    /// Merges `branch` into the worktree's. Stopping on conflicts opens the screen that settles
    /// them.
    pub(crate) fn merge(&mut self, branch: SharedString, cx: &mut Context<Self>) {
        let again = branch.clone();
        let trusted = self
            .worktree
            .trusted_or_ask(cx, |this, _, cx| this.merge(again, cx));
        if !trusted {
            return;
        }
        let worktree = self.worktree.path.clone();
        let merge = self
            .worktree
            .projects
            .update(cx, |projects, cx| projects.merge(&worktree, branch, cx));
        cx.spawn(async move |this, cx| {
            if merge.await.ok() != Some(Merged::Conflicted) {
                return;
            }
            this.update(cx, |this, cx| this.stopped(cx)).ok();
        })
        .detach();
    }

    /// Opens the screen that settles the conflicts a merge or a rebase stopped on. A merge has Git's
    /// message ready here to commit it with, unless something else is typed.
    pub(super) fn stopped(&mut self, cx: &mut Context<Self>) {
        if let Some(merging) = self.worktree.changes(cx).merging().cloned() {
            self.typed_before_merge = self.message.read(cx).text().to_string().into();
            if self.typed_before_merge.is_empty() {
                (self.message).update(cx, |message, cx| {
                    message.set_text_from_top(merging.message.clone(), cx)
                });
            }
        }
        cx.emit(ChangesEvent::ResolvePicked(None));
    }

    /// The message box and the Commit button, which stays on screen however long the list and the
    /// message get.
    pub(super) fn commit_box(&self, changes: &Changes, cx: &mut Context<Self>) -> impl IntoElement {
        let amending = self.amending(cx);
        let amending_line = amending
            .as_ref()
            .map(|commit| self.amending_line(commit, cx));
        let colors = &cx.theme().colors;
        let density = cx.density();
        let staged = changes.staged_count();
        let committing = self.is_running(Control::Commit, cx);
        let rebasing = changes.rebasing();
        let label = match staged {
            _ if committing && rebasing.is_some() => "Continuing…".to_string(),
            _ if committing && amending.is_some() => "Amending…".to_string(),
            _ if committing => "Committing…".to_string(),
            _ if rebasing.is_some() => "Continue rebase".to_string(),
            0 if amending.is_some() => "Amend message".to_string(),
            1 if amending.is_some() => "Amend with 1 file".to_string(),
            staged if amending.is_some() => format!("Amend with {staged} files"),
            _ if changes.merging().is_some() => "Commit merge".to_string(),
            0 => "Nothing staged".to_string(),
            1 => "Commit 1 file".to_string(),
            staged => format!("Commit {staged} files"),
        };
        let shown = self.notice_on(Control::Commit, cx).is_some();
        let ready = changes.offers_commit() || changes.can_continue_rebase();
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
                    .map(|message| match rebasing {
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
            div().flex().justify_end().size_full().child(button)
        })
        .h(COMMIT_HEIGHT)
        .flex_none()
    }
}
