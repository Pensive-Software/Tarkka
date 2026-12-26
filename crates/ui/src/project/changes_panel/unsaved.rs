//! Edits that aren't saved when a commit or a stash is asked for, which Git would leave out. Under
//! Manual saving a dialog asks first, and under Auto they're saved and taken along.

use std::path::PathBuf;

use components::WarningDialog;
use gpui::{AnyElement, App, Context, Window};
use model::{Document, Staging};

use super::{ChangesEvent, ChangesPanel};
use crate::{
    editor::{SAVE, SaveMode},
    popover::{self, ClosePopover, Popover, PopoverHost},
    project::unsaved_files::UnsavedFiles,
    shortcut::shortcut,
    view_callback,
};

/// Git work that takes files as they are on disk or staged, whatever is typed in them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Taking {
    Commit,
    Amend,
    /// Committing a merge, from the commit box or the conflict screen.
    Merge {
        box_shows: bool,
    },
    Rebase,
    Stash,
}

impl Taking {
    /// As in "Save row.rs before committing?".
    fn doing(self) -> &'static str {
        match self {
            Taking::Commit | Taking::Merge { .. } => "committing",
            Taking::Amend => "amending",
            Taking::Rebase => "continuing",
            Taking::Stash => "stashing",
        }
    }

    /// As in "Save and commit".
    fn verb(self) -> &'static str {
        match self {
            Taking::Commit | Taking::Merge { .. } => "commit",
            Taking::Amend => "amend",
            Taking::Rebase => "continue",
            Taking::Stash => "stash",
        }
    }

    /// What happens to the edits. `their` says whose they are, "Its" or "Their".
    fn text(self, their: &str) -> String {
        match self {
            // Without an answer that leaves them out: the stash would take the file they're in
            // from under them, and they couldn't be saved until it's popped.
            Taking::Stash => format!(
                "{their} latest edits aren't saved, so the stash would leave them out. Saving \
                 first puts them in it with your other changes."
            ),
            _ => format!(
                "{their} latest edits aren't saved or staged. Leave out {}s without them and \
                 keeps them in the editor.",
                self.verb()
            ),
        }
    }
}

impl PopoverHost<Taking> for ChangesPanel {
    fn popover(&mut self) -> &mut Popover<Taking> {
        &mut self.unsaved
    }
}

impl ChangesPanel {
    /// Goes ahead with `taking` when it leaves no edits out, and under Auto saving with them saved.
    /// Under Manual saving, asks first.
    pub(super) fn take(&mut self, taking: Taking, window: &mut Window, cx: &mut Context<Self>) {
        let left_out = self.left_out(taking, cx);
        if left_out.is_empty() || !self.saves_by_hand(cx) {
            return self.take_now(taking, left_out, cx);
        }
        self.open_popover(taking, window, cx);
        cx.emit(ChangesEvent::Answered);
    }

    fn saves_by_hand(&self, cx: &App) -> bool {
        SAVE.get_in(self.worktree.scope(), cx) == SaveMode::Manual
    }

    /// The files with edits that `taking` would leave out. A commit already leaves out part of a
    /// file that's partly staged, and staging it again to take its edits would take that part too.
    fn left_out(&self, taking: Taking, cx: &App) -> Vec<PathBuf> {
        let changes = self.worktree.changes(cx);
        let by_hand = self.saves_by_hand(cx);
        let projects = self.worktree.projects.read(cx);
        let unsaved = projects.unsaved_files(&self.worktree.path, cx).into_iter();
        let leaves_out = |document: &Document| match taking {
            // Edits in a file that changed on disk can't be saved whether or not it's stashed. A
            // failed write may work next time, but not once the stash has taken the file.
            Taking::Stash => by_hand || !document.has_conflict(),
            // Auto's save already failed and said so. Trying again would hold up every commit.
            _ if !by_hand && document.failed_to_save() => false,
            _ => (changes.file(document.path()))
                .is_some_and(|file| file.staging() == Staging::Staged),
        };
        unsaved
            .map(|document| document.read(cx))
            .filter(|document| leaves_out(document))
            .map(|document| document.path().to_path_buf())
            .collect()
    }

    fn take_now(&mut self, taking: Taking, unsaved: Vec<PathBuf>, cx: &mut Context<Self>) {
        match taking {
            Taking::Commit => self.commit_now(unsaved, cx),
            Taking::Amend => self.amend_now(unsaved, cx),
            Taking::Merge { box_shows } => self.commit_merge(box_shows, unsaved, cx),
            Taking::Rebase => self.continue_rebase(unsaved, cx),
            Taking::Stash => self.stash_now(unsaved, cx),
        }
    }

    fn answer(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(taking) = self.unsaved.key().copied() else {
            return;
        };
        PopoverHost::<Taking>::close_popover(self, window, cx);
        let unsaved = match save {
            true => self.left_out(taking, cx),
            false => Vec::new(),
        };
        self.take_now(taking, unsaved, cx);
    }

    pub(super) fn unsaved_dialog(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (&taking, opened) = self.unsaved.shown()?;
        let files = UnsavedFiles::new(&self.left_out(taking, cx))?;
        let dialog = WarningDialog::new(
            "unsaved-edits",
            files.title(taking.doing()),
            files.subject.clone(),
            taking.text(files.their),
            format!("{} and {}", files.save, taking.verb()),
        )
        .cancel_keys(shortcut(&ClosePopover, cx))
        .on_cancel(popover::dismiss::<Taking, _>(cx))
        .on_confirm(view_callback(cx, |this: &mut Self, window, cx| {
            this.answer(true, window, cx)
        }));
        let dialog = match taking {
            Taking::Stash => dialog,
            _ => dialog.on_other(
                "Leave out",
                view_callback(cx, |this: &mut Self, window, cx| {
                    this.answer(false, window, cx)
                }),
            ),
        };
        Some(popover::modal::<Taking, _>(
            dialog,
            opened,
            self.worktree.scope(),
            window,
            cx,
        ))
    }
}
