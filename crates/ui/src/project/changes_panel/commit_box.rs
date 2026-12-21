//! The commit box: the message and the Commit button, and what commits from it or fills the
//! message, such as a merge that stopped on conflicts.

use components::{Button, ButtonStyle};
use gpui::{Context, Focusable as _, SharedString, Window, div, prelude::*};
use model::{Changes, Merged, Notice, Notices, Origin, Severity};
use theme::{ActiveTheme, Typeset, dp};

use super::{ChangesEvent, ChangesPanel};
use crate::{
    project::{CommitStaged, Control},
    shortcut::shortcut,
};

impl ChangesPanel {
    /// Commits what's staged with the message typed, then clears the message. With nothing
    /// staged or no message, the button says so instead, and a pushed commit being amended
    /// warns first. Says whether it answered here, with a hint or a warning.
    pub(crate) fn commit_staged(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_running(Control::Commit, cx) {
            return false;
        }
        if let Some(commit) = self.amending(cx) {
            return self.amend_typed(&commit, window, cx);
        }
        let changes = self.worktree.changes(cx);
        if changes.can_continue_rebase() {
            self.continue_rebase(cx);
            return false;
        }
        if !changes.offers_commit() {
            let hint = match changes.conflicted_count() {
                0 => "Stage a file to commit",
                _ => "Resolve the conflicts first",
            };
            return self.hint_on_commit(hint, cx);
        }
        let typed = self.message.read(cx).text().to_string();
        let message = match changes.merging() {
            _ if !typed.trim().is_empty() => self.message_typed(typed),
            Some(merging) => merging.message.to_string(),
            None => {
                window.focus(&self.message.focus_handle(cx), cx);
                return self.hint_on_commit("Write a commit message first", cx);
            }
        };
        self.run_git(
            Control::Commit,
            |projects, worktree, cx| projects.commit(worktree, message, cx),
            |this, (), cx| this.committed(cx),
            cx,
        );
        false
    }

    /// Says `hint` on Commit in place of committing, which answers here, so the view shows this
    /// panel for it.
    pub(super) fn hint_on_commit(&self, hint: &'static str, cx: &mut Context<Self>) -> bool {
        self.show_notice(Control::Commit, Notice::hint(hint), cx);
        true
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

    /// Merges `branch` into the worktree's. Stopping on conflicts leaves them to resolve, with
    /// Git's message for the merge in place of an empty commit message.
    pub(crate) fn merge(&mut self, branch: SharedString, cx: &mut Context<Self>) {
        if !self.worktree.trusted_or_ask(cx) {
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
            this.update(cx, |this, cx| this.merge_stopped(cx)).ok();
        })
        .detach();
    }

    /// Says how many conflicted files the merge stopped on, and offers Git's message to commit it
    /// with.
    pub(crate) fn merge_stopped(&mut self, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        if changes.merging().is_none() {
            return;
        }
        let conflicts = changes.conflicted_count();
        Notices::post(
            Notice {
                severity: Severity::Warning,
                origin: Origin::Git,
                title: match conflicts {
                    1 => "Merge stopped on 1 conflicted file".into(),
                    conflicts => format!("Merge stopped on {conflicts} conflicted files").into(),
                },
                detail: Some("Settle each file's conflicts, then commit".into()),
            },
            cx,
        );
        self.offer_merge_message(cx);
    }

    /// Puts Git's message for the merge left to finish in the commit box, unless one is typed.
    pub(super) fn offer_merge_message(&mut self, cx: &mut Context<Self>) {
        let Some(merging) = self.worktree.changes(cx).merging().cloned() else {
            return;
        };
        self.message.update(cx, |message, cx| {
            if message.text().is_empty() {
                message.set_text(merging.message.to_string(), cx);
            }
        });
    }

    /// The message box and the Commit button, which stays on screen however long the list gets.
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
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .p_2()
            .border_t_1()
            .border_color(colors.border_subtle)
            .children(amending_line)
            .child(
                div()
                    .debug_selector(|| format!("commit-message:{}", self.message.read(cx).text()))
                    .h(density.row_height * 2. - dp(4.))
                    .px_2()
                    .py_1p5()
                    .rounded(density.radius_md)
                    .border_1()
                    .border_color(colors.border_subtle)
                    .typeset(density.body)
                    // Continuing a rebase keeps the commit's own message, so there's none to type.
                    .map(|message| match rebasing {
                        Some(rebasing) => message
                            .overflow_hidden()
                            .text_color(colors.text_muted)
                            .child(rebasing.message.clone()),
                        None => message
                            .bg(colors.surface_raised)
                            .text_color(colors.text_strong)
                            .child(self.message.clone()),
                    }),
            )
            .child(
                div().flex().justify_end().child(
                    self.with_notice(
                        Control::Commit,
                        self.result_button("commit", Control::Commit, label, cx)
                            .style(ButtonStyle::Outline)
                            .when_some(shortcut(&CommitStaged, cx), Button::shortcut)
                            .disabled(!ready && amending.is_none() && !committing && !shown)
                            .busy(committing)
                            .on_click(|window: &mut Window, cx| {
                                window.dispatch_action(Box::new(CommitStaged), cx)
                            }),
                        cx,
                    ),
                ),
            )
    }
}
