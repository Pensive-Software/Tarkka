//! Amending the branch's newest commit from the commit box and taking it back off the branch,
//! with a warning before either changes a commit that's already pushed.

use std::path::PathBuf;

use components::{IconButton, IconName, WarningDialog};
use gpui::{AnyElement, App, Context, SharedString, Window, div, prelude::*};
use model::{Commit, short_sha};
use theme::{ActiveTheme, Typeset};

use super::{ChangesEvent, ChangesPanel, undo_line::UndoLine, unsaved::Taking};
use crate::{
    popover::{self, ClosePopover, Popover, PopoverHost},
    project::Control,
    shortcut::shortcut,
    view_callback,
};

/// Waits for an answer when the newest commit is pushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rewrite {
    Amend,
    Undo,
}

impl Rewrite {
    fn title(self) -> &'static str {
        match self {
            Rewrite::Amend => "Amend a pushed commit?",
            Rewrite::Undo => "Undo a pushed commit?",
        }
    }

    fn warning(self) -> String {
        let does = match self {
            Rewrite::Amend => {
                "Amending replaces it with a new commit, so the remote and this branch will \
                 disagree."
            }
            Rewrite::Undo => "Undoing takes it off this branch while the remote keeps it.",
        };
        format!(
            "{does} The next push has to be a force push, which Tarkka can't do yet, so it \
             happens in a terminal."
        )
    }

    fn confirm(self) -> &'static str {
        match self {
            Rewrite::Amend => "Amend anyway",
            Rewrite::Undo => "Undo anyway",
        }
    }
}

impl PopoverHost<Rewrite> for ChangesPanel {
    fn popover(&mut self) -> &mut Popover<Rewrite> {
        &mut self.warning
    }
}

impl ChangesPanel {
    /// The branch's newest commit, while Git can amend it or take it off.
    pub(super) fn rewritable(&self, cx: &App) -> Option<Commit> {
        let changes = self.worktree.changes(cx);
        let newest = changes.commits.first().filter(|_| changes.can_rewrite());
        newest.cloned()
    }

    /// The commit the commit box is amending, which is only ever the newest.
    pub(super) fn amending(&self, cx: &App) -> Option<Commit> {
        let amending = self.amending.as_ref()?;
        self.rewritable(cx).filter(|commit| commit.sha == *amending)
    }

    /// Returns whether there was a commit to amend.
    pub(crate) fn start_amend(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(commit) = self.rewritable(cx) else {
            return false;
        };
        self.amending = Some(commit.sha.clone());
        self.message.update(cx, |input, cx| {
            input.set_text_from_top(commit.message(), cx)
        });
        self.focus_message(window, cx);
        cx.notify();
        true
    }

    pub(super) fn cancel_amend(&mut self, cx: &mut Context<Self>) {
        self.amending = None;
        self.message.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    /// Warns first when the commit is pushed.
    pub(super) fn amend_typed(
        &mut self,
        commit: &Commit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if commit.pushed {
            self.open_popover(Rewrite::Amend, window, cx);
            return cx.emit(ChangesEvent::Answered);
        }
        self.take(Taking::Amend, window, cx);
    }

    pub(super) fn amend_now(&mut self, unsaved: Vec<PathBuf>, cx: &mut Context<Self>) {
        let message = self.message.read(cx).text().to_string();
        self.run_git(
            Control::Commit,
            |projects, worktree, cx| projects.amend(worktree, message, unsaved, cx),
            |this, (), cx| {
                this.amending = None;
                this.committed(cx)
            },
            cx,
        );
    }

    fn undo_amend(&mut self, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        self.worktree
            .projects
            .update(cx, |projects, cx| projects.undo_amend(&worktree, cx))
            .detach();
    }

    /// Warns first when the commit is pushed. A merge stays, since committing its changes again
    /// wouldn't make a merge.
    pub(crate) fn undo_last_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let undoable = self.worktree.changes(cx).can_undo_commit();
        let Some(commit) = self.rewritable(cx).filter(|_| undoable) else {
            return;
        };
        let trusted = self.worktree.trusted_or_ask(cx, Self::undo_last_commit);
        if !trusted {
            return;
        }
        match commit.pushed {
            true => self.open_popover(Rewrite::Undo, window, cx),
            false => self.undo_commit_now(commit, cx),
        }
        cx.emit(ChangesEvent::Answered);
    }

    /// Puts the commit's message in the commit box unless something is typed there, so committing
    /// again makes it as it was.
    fn undo_commit_now(&mut self, commit: Commit, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        let undo = self
            .worktree
            .projects
            .update(cx, |projects, cx| projects.undo_commit(&worktree, cx));
        cx.spawn(async move |this, cx| {
            if undo.await.is_err() {
                return;
            }
            this.update(cx, |this, cx| {
                this.amending = None;
                this.set_uncommitted_open(true, cx);
                this.message.update(cx, |input, cx| {
                    if input.text().is_empty() {
                        input.set_text_from_top(commit.message(), cx);
                    }
                });
                cx.emit(ChangesEvent::CommitUndone(commit.sha.clone()));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn confirm_rewrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rewrite) = self.warning.key().copied() else {
            return;
        };
        PopoverHost::<Rewrite>::close_popover(self, window, cx);
        match (rewrite, self.rewritable(cx)) {
            (Rewrite::Amend, Some(_)) => self.take(Taking::Amend, window, cx),
            (Rewrite::Undo, Some(commit)) => self.undo_commit_now(commit, cx),
            (_, None) => {}
        }
    }

    pub(super) fn rewrite_warning(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (rewrite, opened) = self.warning.shown()?;
        let commit = self.rewritable(cx)?;
        let upstream = self.worktree.changes(cx).upstream.as_ref()?.remote.clone();
        let subject = format!("{} is on {upstream}", short_sha(&commit.sha));
        let dialog = WarningDialog::new(
            "rewrite-warning",
            rewrite.title(),
            subject,
            rewrite.warning(),
            rewrite.confirm(),
        )
        .cancel_keys(shortcut(&ClosePopover, cx))
        .on_cancel(popover::dismiss::<Rewrite, _>(cx))
        .on_confirm(view_callback(cx, Self::confirm_rewrite));
        Some(popover::modal::<Rewrite, _>(
            dialog,
            opened,
            self.worktree.scope(),
            window,
            cx,
        ))
    }

    pub(super) fn amending_line(&self, commit: &Commit, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        div()
            .debug_selector(|| "amending".into())
            .flex()
            .items_center()
            .gap_1p5()
            .pl_0p5()
            .typeset(density.small)
            .text_color(colors.text_faint)
            .child("Amending")
            .child(
                div()
                    .flex_1()
                    .font_family(theme.fonts.code.clone())
                    .text_color(colors.text_muted)
                    .child(short_sha(&commit.sha).to_owned()),
            )
            .child(
                IconButton::new("stop-amending", IconName::X)
                    .tooltip("Stop amending")
                    .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                        this.cancel_amend(cx)
                    })),
            )
            .into_any_element()
    }

    pub(super) fn amended_line(
        &self,
        replaced: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let line = UndoLine {
            kind: "amend",
            id: replaced.clone(),
            icon: IconName::RotateCcw,
            done: "Amended",
            what: short_sha(replaced).to_owned().into(),
            hold: |this: &mut Self, hovered, cx: &mut Context<Self>| {
                let worktree = this.worktree.path.clone();
                this.worktree.projects.update(cx, |projects, cx| {
                    projects.hold_amended(&worktree, hovered, cx)
                });
            },
            undo: Self::undo_amend,
        };
        self.undo_line(line, cx)
    }
}
