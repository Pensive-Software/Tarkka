//! Ending the terminals and runs of deleted worktrees, which nothing shows any more.

use std::path::Path;

use gpui::{App, Context, Entity};

use super::Projects;
use crate::{Runs, Terminals};

impl Projects {
    /// Ends the terminals and runs in each worktree that goes without [`Self::remove_worktree`]
    /// succeeding: something outside Tarkka deleted it, or Git did and then failed.
    pub fn end_processes_with_worktrees(projects: &Entity<Self>, cx: &mut App) {
        cx.observe(projects, |projects, cx| {
            projects.update(cx, |projects, cx| projects.end_left_behind(cx))
        })
        .detach();
    }

    /// A read can miss a worktree that's still there, so a folder missing from the projects only
    /// has its processes ended once the disk says its worktree is gone too.
    fn end_left_behind(&self, cx: &mut Context<Self>) {
        let (Some(terminals), Some(runs)) = (Terminals::try_global(cx), Runs::try_global(cx))
        else {
            return;
        };
        let mut unlisted = terminals.read(cx).folders(cx);
        unlisted.extend(runs.read(cx).folders());
        unlisted.retain(|folder| !self.lists(folder));
        if unlisted.is_empty() {
            return;
        }
        let checked = terminals.update(cx, |terminals, cx| terminals.left_behind(unlisted, cx));
        cx.spawn(async move |this, cx| {
            let Ok(left_behind) = checked.await else {
                return;
            };
            this.update(cx, |this, cx| {
                for folder in left_behind.iter().filter(|folder| !this.lists(folder)) {
                    end_processes_in(folder, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether `folder` is a worktree of a project here, or a bare repository's own folder, which
    /// is never among the worktrees.
    fn lists(&self, folder: &Path) -> bool {
        self.projects.iter().any(|project| {
            let repository = &project.repository;
            repository.root == folder || repository.worktrees.iter().any(|it| it.path == folder)
        })
    }
}

pub(super) fn end_processes_in(folder: &Path, cx: &mut App) {
    if let Some(terminals) = Terminals::try_global(cx) {
        terminals.update(cx, |terminals, cx| terminals.end_in(folder, cx));
    }
    if let Some(runs) = Runs::try_global(cx) {
        runs.update(cx, |runs, cx| runs.end_in(folder, cx));
    }
}
