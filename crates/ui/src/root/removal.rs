//! Deleting what a row of the palette's lists names, and leaving a worktree that's gone.

use std::path::PathBuf;

use gpui::{Context, Window};
use model::{Desktop, Loss, Notice, Notices, Origin, ProjectId};

use super::Tarkka;
use crate::{
    palette::{Deletion, Target},
    project::StashVerb,
};

impl Tarkka {
    /// The worktree Git runs in for `project`: the one shown when it's the project's, or else
    /// its main one.
    pub(super) fn worktree_for_git(
        &self,
        project: ProjectId,
        cx: &Context<Self>,
    ) -> Option<PathBuf> {
        match self.shown_worktree(cx) {
            Some((shown, worktree)) if shown == project => Some(worktree.to_path_buf()),
            _ => {
                let project = self.projects.read(cx).project(project)?;
                Some(project.repository.root.clone())
            }
        }
    }

    /// Deletes the worktree or branch, losing work only as `loss` accepts, or drops the stash and
    /// closes the list, since the Changes panel says how that went. An untrusted repository asks
    /// for trust first, since Tarkka only reads it, and then opens the list again to show it going.
    pub(super) fn delete(
        &mut self,
        deletion: Deletion,
        loss: Loss,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = deletion.project;
        if self.projects.read(cx).trusts(project) != Some(true) {
            self.close_palette(window, cx);
            self.ask_trust_to(project, window, cx, move |this, window, cx| {
                this.show_palette(window, cx);
                this.delete(deletion, loss, window, cx)
            });
            return;
        }
        let Some(from) = self.worktree_for_git(project, cx) else {
            return;
        };
        let projects = self.projects.clone();
        let deleted = match deletion.target {
            Target::Worktree { folder, .. } => projects.update(cx, |projects, cx| {
                projects.remove_worktree(project, &from, folder, loss, cx)
            }),
            Target::Branch(branch) => projects.update(cx, |projects, cx| {
                projects.delete_branch(project, &from, branch, loss, cx)
            }),
            Target::Stash(sha) => {
                return self.close_palette_for(window, cx, |view, _, cx| {
                    view.use_stash(StashVerb::Drop, sha, cx)
                });
            }
        };
        // The notices say how it went.
        deleted.detach();
    }

    /// Shows the project's main worktree, and says why, once the worktree shown is no longer one
    /// of the project's: another window deleted it, or something outside Tarkka did.
    pub(super) fn leave_deleted_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, worktree)) = self.shown_worktree(cx) else {
            return;
        };
        let Some(project) = self.projects.read(cx).project(id) else {
            return;
        };
        let repository = &project.repository;
        let listed = repository.worktrees.iter().any(|it| it.path == worktree);
        // A bare repository's own folder is never listed.
        if listed || repository.root == worktree {
            return;
        }
        let gone = Desktop::global(cx).shown(worktree);
        // A warning would wait in the badge, and the window changing needs saying now.
        let notice = Notice {
            detail: Some(format!("{gone}\nShowing {}'s main worktree", project.name).into()),
            ..Notice::done("Worktree deleted", Origin::Git)
        };
        self.show_project(id, window, cx);
        Notices::post(notice, cx);
    }
}
