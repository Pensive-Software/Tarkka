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
        let changes = self.changes(cx);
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
    /// pushed. Without a message, the button says so instead.
    pub(super) fn amend_typed(
        &mut self,
        commit: &Commit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.message.read(cx).text().trim().is_empty() {
            window.focus(&self.message.focus_handle(cx), cx);
            let notice = model::Notice::hint("Write a commit message first");
            return self.show_notice(Control::Commit, notice, cx);
        }
        if commit.pushed {
            self.open_popover(Rewrite::Amend, window, cx);
        } else {
            self.amend_now(commit, cx);
        }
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
        let worktree = self.worktree.clone();
        self.projects
            .update(cx, |projects, cx| projects.undo_amend(&worktree, cx))
            .detach();
    }

    /// Takes the newest commit off the branch, after a warning when it's pushed, and says
    /// whether it started without one. Its changes stay staged. A merge stays, since committing
    /// its changes again wouldn't make a merge.
    pub(crate) fn undo_last_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let undoable = self.changes(cx).can_undo_commit();
        match self.rewritable(cx).filter(|_| undoable) {
            Some(commit) if commit.pushed => {
                self.open_popover(Rewrite::Undo, window, cx);
                false
            }
            Some(commit) => self.undo_commit_now(commit, cx),
            None => false,
        }
    }

    /// Undoes `commit`, and puts its title in the commit box unless something is typed there,
    /// so committing again makes it as it was. Its files show uncommitted. Says whether it
    /// started.
    fn undo_commit_now(&mut self, commit: Commit, cx: &mut Context<Self>) -> bool {
        if !self.trusted_or_ask(cx) {
            return false;
        }
        let worktree = self.worktree.clone();
        let undo = self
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
        let upstream = self.changes(cx).upstream.as_ref()?.remote.clone();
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
            self.scope(),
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
                let worktree = this.worktree.clone();
                this.projects.update(cx, |projects, cx| {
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

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use model::fixtures;

    use super::{super::in_view, *};
    use crate::{
        project::{CommitStaged, ProjectView},
        test_support::{click, project_window},
    };

    fn newest(panel: &Entity<ChangesPanel>, cx: &mut VisualTestContext) -> Commit {
        panel.read_with(cx, |panel, cx| panel.changes(cx).commits[0].clone())
    }

    fn typed(panel: &Entity<ChangesPanel>, cx: &mut VisualTestContext) -> String {
        panel.read_with(cx, |panel, cx| panel.message.read(cx).text().to_string())
    }

    fn type_title(panel: &Entity<ChangesPanel>, title: &str, cx: &mut VisualTestContext) {
        panel.update(cx, |panel, cx| {
            panel
                .message
                .update(cx, |input, cx| input.set_text(title.to_owned(), cx))
        });
    }

    fn press_commit(view: &Entity<ProjectView>, cx: &mut VisualTestContext) {
        view.update_in(cx, |view, window, cx| {
            view.commit_staged(&CommitStaged, window, cx)
        });
        cx.run_until_parked();
    }

    fn is_amending(panel: &Entity<ChangesPanel>, cx: &mut VisualTestContext) -> bool {
        panel.read_with(cx, |panel, cx| panel.amending(cx).is_some())
    }

    fn warning(panel: &Entity<ChangesPanel>, cx: &mut VisualTestContext) -> Option<Rewrite> {
        panel.read_with(cx, |panel, _| panel.warning.key().copied())
    }

    #[gpui::test]
    async fn amending_retitles_the_newest_commit_and_undo_puts_it_back(cx: &mut TestAppContext) {
        let (view, _, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        let panel = in_view(&view, cx);
        let old = newest(&panel, cx);
        assert!(old.description.is_some(), "the sample has no description");
        view.update_in(cx, |view, window, cx| view.start_amend(window, cx));
        assert_eq!(typed(&panel, cx), old.title.as_ref());
        assert!(is_amending(&panel, cx));

        type_title(&panel, "A better title", cx);
        press_commit(&view, cx);
        let amended = newest(&panel, cx);
        assert_ne!(amended.sha, old.sha);
        assert_eq!(amended.title, "A better title");
        assert_eq!(amended.description, old.description);
        assert_eq!(typed(&panel, cx), "");
        assert!(!is_amending(&panel, cx));

        let undo = cx.debug_bounds("undo-amend").expect("Undo isn't drawn");
        click(cx, undo.center());
        cx.run_until_parked();
        assert_eq!(newest(&panel, cx).sha, old.sha);
        assert!(cx.debug_bounds("undo-amend").is_none());
    }

    #[gpui::test]
    async fn stopping_an_amend_leaves_the_commit_and_empties_the_box(cx: &mut TestAppContext) {
        let (view, _, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        let panel = in_view(&view, cx);
        let old = newest(&panel, cx);
        view.update_in(cx, |view, window, cx| view.start_amend(window, cx));
        panel.update(cx, |panel, cx| panel.cancel_amend(cx));
        assert!(!is_amending(&panel, cx));
        assert_eq!(typed(&panel, cx), "");
        press_commit(&view, cx);
        assert_eq!(newest(&panel, cx).sha, old.sha, "it amended after all");
    }

    #[gpui::test]
    async fn an_undone_commit_is_made_again_as_it_was_by_committing(cx: &mut TestAppContext) {
        let (view, _, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        let panel = in_view(&view, cx);
        let old = newest(&panel, cx);
        view.update_in(cx, |view, window, cx| view.undo_last_commit(window, cx));
        cx.run_until_parked();
        assert_ne!(newest(&panel, cx).sha, old.sha);
        assert_eq!(typed(&panel, cx), old.title.as_ref());

        press_commit(&view, cx);
        let again = newest(&panel, cx);
        assert_eq!(again.title, old.title);
        assert_eq!(again.description, old.description);
        let paths = |commit: &Commit| -> Vec<_> {
            commit.files.iter().map(|file| file.path.clone()).collect()
        };
        for path in paths(&old) {
            assert!(paths(&again).contains(&path), "{}", path.display());
        }
    }

    #[gpui::test]
    async fn a_pushed_commit_is_only_changed_after_the_warning(cx: &mut TestAppContext) {
        let (view, _, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        let panel = in_view(&view, cx);
        cx.update(|window, _| window.activate_window());
        view.update(cx, |view, cx| view.sync(Control::Push, cx));
        cx.run_until_parked();
        let pushed = newest(&panel, cx);
        assert!(pushed.pushed);

        view.update_in(cx, |view, window, cx| view.start_amend(window, cx));
        type_title(&panel, "Amended after the push", cx);
        press_commit(&view, cx);
        assert_eq!(warning(&panel, cx), Some(Rewrite::Amend));
        assert_eq!(newest(&panel, cx).sha, pushed.sha);

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(warning(&panel, cx), None);
        assert_eq!(newest(&panel, cx).sha, pushed.sha);
        assert!(is_amending(&panel, cx), "cancelling stopped the amend");

        press_commit(&view, cx);
        let confirm = cx.debug_bounds("confirm-warning").expect("no warning");
        click(cx, confirm.center());
        cx.run_until_parked();
        assert_eq!(newest(&panel, cx).title, "Amended after the push");
        assert_eq!(warning(&panel, cx), None);
    }

    #[gpui::test]
    async fn undoing_a_pushed_commit_warns_first(cx: &mut TestAppContext) {
        let (view, _, cx) = project_window(fixtures::TARKKA_ROOT.into(), cx).await;
        let panel = in_view(&view, cx);
        view.update(cx, |view, cx| view.sync(Control::Push, cx));
        cx.run_until_parked();
        let pushed = newest(&panel, cx);
        view.update_in(cx, |view, window, cx| view.undo_last_commit(window, cx));
        cx.run_until_parked();
        assert_eq!(warning(&panel, cx), Some(Rewrite::Undo));
        assert_eq!(newest(&panel, cx).sha, pushed.sha);

        let confirm = cx.debug_bounds("confirm-warning").expect("no warning");
        click(cx, confirm.center());
        cx.run_until_parked();
        assert_ne!(newest(&panel, cx).sha, pushed.sha);
    }

    /// Harbor's sample is partway through a merge, where Git refuses both.
    #[gpui::test]
    async fn a_merge_left_to_finish_keeps_the_newest_commit_as_it_is(cx: &mut TestAppContext) {
        let (view, _, cx) = project_window("~/code/harbor".into(), cx).await;
        let panel = in_view(&view, cx);
        let commits = panel.read_with(cx, |panel, cx| panel.changes(cx).commits.len());
        assert!(commits > 0, "the sample has no commit to refuse");
        view.update_in(cx, |view, window, cx| {
            view.start_amend(window, cx);
            view.undo_last_commit(window, cx);
        });
        cx.run_until_parked();
        assert!(!is_amending(&panel, cx));
        let left = panel.read_with(cx, |panel, cx| panel.changes(cx).commits.len());
        assert_eq!(left, commits);
    }
}
