//! What Git work says when it ended without doing what was asked: there was nothing to do, or it
//! stopped on conflicts in a worktree that isn't open.

use gpui::App;

use super::{GitWork, Operation, Projects, operations::folder_name};
use crate::{Detail, Notice, Origin, Severity};

impl Projects {
    pub(super) fn up_to_date(&self, operation: &Operation, cx: &App) -> Notice {
        let remote = |worktree| {
            Some(
                self.changes(worktree, cx)?
                    .upstream
                    .as_ref()?
                    .remote
                    .clone(),
            )
        };
        let (title, detail) = match operation {
            Operation::Merge { worktree, branch } => {
                let project = self.project_at(worktree);
                let into = project.and_then(|project| self.branch(project, worktree));
                let has = into.map(|into| format!("{into} already has {branch}"));
                ("Nothing to merge", has)
            }
            Operation::Git {
                worktree,
                work: GitWork::Push,
            } => {
                let has = remote(worktree).map(|remote| format!("{remote} has every commit"));
                ("Nothing to push", has)
            }
            Operation::Git {
                worktree,
                work: GitWork::Pull,
            } => {
                let with = remote(worktree).map(|remote| format!("Up to date with {remote}"));
                ("Nothing to pull", with)
            }
            _ => return operation.done(),
        };
        Notice {
            severity: Severity::Neutral,
            origin: Origin::Git,
            title: title.into(),
            detail: detail.map(Into::into),
        }
    }

    /// `None` where the worktree is open.
    pub(super) fn elsewhere(&self, operation: &Operation, cx: &App) -> Option<Notice> {
        let worktree = operation.worktree()?;
        if self.open.claimed(worktree) {
            return None;
        }
        let place = folder_name(worktree);
        let title = match operation {
            Operation::Git { work, .. } => match work {
                GitWork::EndSettling => {
                    return Some(Notice {
                        detail: Some(format!("In {place}").into()),
                        ..Notice::done("Finished the conflicts", Origin::Git)
                    });
                }
                GitWork::Pull => "Pull stopped on conflicts",
                GitWork::ContinueRebase => "Rebase stopped on conflicts",
                GitWork::PopStash => "Popped with conflicts",
                GitWork::ApplyStash => "Applied with conflicts",
                _ => return None,
            },
            _ => "Merge stopped on conflicts",
        };
        let files = match self.changes(worktree, cx)?.conflicted_count() {
            1 => "1 file".to_owned(),
            count => format!("{count} files"),
        };
        Some(Notice {
            severity: Severity::Warning,
            origin: Origin::Git,
            title: title.into(),
            detail: Some(Detail::plain(format!("{files} to settle in {place}"))),
        })
    }
}

#[cfg(test)]
mod tests;
