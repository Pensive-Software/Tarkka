//! What Git work says when it ended without doing what was asked: there was nothing to do, or it
//! stopped on conflicts in a worktree that isn't open.

use gpui::App;

use super::{GitWork, Operation, Projects, operations::folder_name};
use crate::{Detail, Notice, Origin, Severity};

impl Projects {
    pub(super) fn up_to_date(&self, operation: &Operation, cx: &App) -> Notice {
        let (title, detail) = match operation {
            Operation::Merge { worktree, branch } => {
                let project = self.project_at(worktree);
                let into = project.and_then(|project| self.branch(project, worktree));
                let has = into.map(|into| format!("{into} already has {branch}"));
                ("Nothing to merge", has)
            }
            Operation::Git {
                worktree,
                work: GitWork::Pull,
            } => {
                let changes = self.changes(worktree, cx);
                let upstream = changes.and_then(|it| it.upstream.as_ref());
                let with = upstream.map(|it| format!("Up to date with {}", it.remote));
                ("Nothing to pull", with)
            }
            // It can go to another remote than the upstream's.
            _ => ("Nothing to push", None),
        };
        Notice {
            severity: Severity::Neutral,
            detail: detail.map(Into::into),
            ..Notice::done(title, Origin::Git)
        }
    }

    pub(super) fn elsewhere(&self, operation: &Operation, cx: &App) -> Option<Notice> {
        let worktree = operation.worktree()?;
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
        let settle = match self.changes(worktree, cx)?.conflicted_count() {
            0 => format!("In {place}"),
            1 => format!("1 file to settle in {place}"),
            count => format!("{count} files to settle in {place}"),
        };
        Some(Notice {
            severity: Severity::Warning,
            detail: Some(Detail::plain(settle)),
            ..Notice::done(title, Origin::Git)
        })
    }
}
