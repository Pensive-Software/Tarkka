//! Amending the branch's newest commit from the commit box and taking it back off the branch,
//! with a warning before either changes a commit that's already pushed.

use components::{IconButton, IconName, WarningDialog};
use gpui::{AnyElement, App, Context, Focusable as _, SharedString, Window, div, prelude::*};
use model::{Commit, short_sha};
use theme::{ActiveTheme, Typeset};

use super::{ChangesEvent, ChangesPanel, undo_line::UndoLine};
use crate::{
    popover::{self, ClosePopover, Popover, PopoverHost},
    project::Control,
    shortcut::shortcut,
    view_callback,
};

/// A change to the newest commit, which waits for an answer when that commit is pushed.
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

    /// What it does to a pushed commit, and what that means for the next push.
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

    /// Starts amending the newest commit, and says whether it could: its title goes in the
    /// commit box, with the focus in it. The box holds one line, so the description stays with
    /// the commit.
    pub(crate) fn start_amend(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(commit) = self.rewritable(cx) else {
            return false;
        };
        self.amending = Some(commit.sha.clone());
        self.message
            .update(cx, |input, cx| input.set_text(commit.title.clone(), cx));
        self.focus_message(window, cx);
        cx.notify();
        true
    }

    /// Leaves the commit as it was, and the commit box empty.
    pub(super) fn cancel_amend(&mut self, cx: &mut Context<Self>) {
        self.amending = None;
        self.message.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    /// Amends `commit` with what's staged and the message typed, after a warning when it's
    /// pushed. Without a message, the button says so instead. Says whether it answered with a
    /// hint or a warning.
    pub(super) fn amend_typed(
        &mut self,
        commit: &Commit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.message.read(cx).text().trim().is_empty() {
            window.focus(&self.message.focus_handle(cx), cx);
            let notice = model::Notice::hint("Write a commit message first");
            self.show_notice(Control::Commit, notice, cx);
            return true;
        }
        if commit.pushed {
            self.open_popover(Rewrite::Amend, window, cx);
            return true;
        }
        self.amend_now(commit, cx);
        false
    }

    /// Amends `commit` under the title typed, with the description it has.
    fn amend_now(&mut self, commit: &Commit, cx: &mut Context<Self>) {
        let message = described(self.message.read(cx).text(), commit);
        self.run_git(
            Control::Commit,
            |projects, worktree, cx| projects.amend(worktree, message, cx),
            |this, (), cx| {
                this.amending = None;
                this.committed(cx)
            },
            cx,
        );
    }

    /// Puts back the commit the last amend replaced.
    fn undo_amend(&mut self, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        self.worktree
            .projects
            .update(cx, |projects, cx| projects.undo_amend(&worktree, cx))
            .detach();
    }

    /// Takes the newest commit off the branch, after a warning when it's pushed, and says
    /// whether it started or warned. Its changes stay staged. A merge stays, since committing
    /// its changes again wouldn't make a merge.
    pub(crate) fn undo_last_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let undoable = self.worktree.changes(cx).can_undo_commit();
        match self.rewritable(cx).filter(|_| undoable) {
            Some(commit) if commit.pushed => {
                self.open_popover(Rewrite::Undo, window, cx);
                true
            }
            Some(commit) => self.undo_commit_now(commit, cx),
            None => false,
        }
    }

    /// Undoes `commit`, and puts its title in the commit box unless something is typed there,
    /// so committing again makes it as it was. Its files show uncommitted. Says whether it
    /// started.
    fn undo_commit_now(&mut self, commit: Commit, cx: &mut Context<Self>) -> bool {
        if !self.worktree.trusted_or_ask(cx) {
            return false;
        }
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
                        input.set_text(commit.title.clone(), cx);
                    }
                });
                this.undone = Some(commit.clone());
                cx.emit(ChangesEvent::CommitUndone(commit.sha.clone()));
                cx.notify();
            })
            .ok();
        })
        .detach();
        true
    }

    /// The message to commit with when `typed` is in the commit box: with the description of the
    /// commit last undone, while the box still holds that commit's title, since it can't show a
    /// description to keep.
    pub(super) fn message_typed(&mut self, typed: String) -> String {
        match self.undone.take() {
            Some(undone) if typed.trim() == undone.title.as_ref() => {
                described(typed.trim(), &undone)
            }
            _ => typed,
        }
    }

    /// Goes ahead with what the warning asked about.
    fn confirm_rewrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rewrite) = self.warning.key().copied() else {
            return;
        };
        PopoverHost::<Rewrite>::close_popover(self, window, cx);
        match (rewrite, self.rewritable(cx)) {
            (Rewrite::Amend, Some(commit)) => self.amend_now(&commit, cx),
            (Rewrite::Undo, Some(commit)) => {
                self.undo_commit_now(commit, cx);
            }
            (_, None) => {}
        }
    }

    /// The warning over the whole window while it waits for an answer. A click beside it, or
    /// Escape, cancels.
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

    /// The line over the commit box's message while it amends `commit`: which commit, and the
    /// button that stops.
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

    /// The line an amend leaves under the commit it made: which commit it replaced, and Undo.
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

    /// Opens the warning about `rewrite`, as picking it on a pushed commit does.
    #[cfg(feature = "mocks")]
    pub fn show_rewrite_warning(
        &mut self,
        rewrite: Rewrite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_popover(rewrite, window, cx);
    }
}

/// A message with `title` and the description `commit` has, under a blank line.
fn described(title: &str, commit: &Commit) -> String {
    match &commit.description {
        Some(description) => format!("{title}\n\n{description}"),
        None => title.to_owned(),
    }
}
