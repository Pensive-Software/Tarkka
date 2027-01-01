//! What the project's views call what's in progress: a merge, a rebase or conflicts left to settle.

use components::IconName;
use gpui::SharedString;
use model::{Changes, InProgress, LeftBy};

pub(super) struct Wording {
    pub icon: IconName,
    /// Goes before `name`, as in "Rebasing onto main".
    pub doing: &'static str,
    /// The branch being merged in, the one a rebase puts its commits on, or what's being brought
    /// back, copied or undone.
    pub name: SharedString,
    /// Whether `name` is one Git has, such as a branch's, and not just words.
    pub names_ref: bool,
    /// Which commit a rebase stopped on, as in "Commit 1 of 3".
    pub stopped: Option<String>,
    /// What it's ready for once nothing is conflicted.
    pub ready: &'static str,
    pub finish: &'static str,
    pub finishing: &'static str,
    /// What finishes it from the conflict screen, and the same for where there's less room.
    pub last_step: [&'static str; 2],
    /// What a file that it leaves deleted says.
    pub deleted: &'static str,
}

impl Wording {
    /// `None` with nothing in progress.
    pub fn of(changes: &Changes) -> Option<Self> {
        Some(match changes.in_progress.as_ref()? {
            InProgress::Merge(merging) => Self {
                icon: IconName::GitMerge,
                doing: "Merging",
                name: merging.from.clone(),
                names_ref: true,
                stopped: None,
                ready: "Ready to commit",
                finish: "Commit merge",
                finishing: "Committing…",
                last_step: ["Commit merge", "Commit"],
                deleted: "Deleted in this merge",
            },
            InProgress::Rebase(rebasing) => Self {
                icon: IconName::GitCommitHorizontal,
                doing: "Rebasing onto",
                name: rebasing.onto.clone(),
                names_ref: true,
                stopped: Some(rebasing.place()),
                ready: "Ready to continue",
                finish: "Continue rebase",
                finishing: "Continuing…",
                last_step: match rebasing.is_last() {
                    true => ["Finish rebase", "Finish"],
                    false => ["Continue rebase", "Continue"],
                },
                deleted: "Deleted in this commit",
            },
            InProgress::Settling(settling) => {
                let (icon, doing, name) = settling_words(&settling.left_by);
                let done = Self {
                    icon,
                    doing,
                    name,
                    names_ref: !matches!(settling.left_by, LeftBy::Stash | LeftBy::Unknown),
                    stopped: None,
                    ready: "Ready to finish",
                    finish: "Done",
                    finishing: "Finishing…",
                    last_step: ["Done"; 2],
                    deleted: "Deleted",
                };
                match changes.copying() {
                    None => done,
                    Some(copying) if changes.copies_nothing() => match copying.more_follow {
                        false => done,
                        true => Self {
                            ready: "Ready to continue",
                            finish: "Continue cherry-pick",
                            finishing: "Continuing…",
                            last_step: ["Continue cherry-pick", "Continue"],
                            ..done
                        },
                    },
                    Some(_) => Self {
                        ready: "Ready to commit",
                        finish: "Commit cherry-pick",
                        finishing: "Committing…",
                        last_step: ["Commit cherry-pick", "Commit"],
                        deleted: "Deleted in this commit",
                        ..done
                    },
                }
            }
        })
    }
}

fn settling_words(left_by: &LeftBy) -> (IconName, &'static str, SharedString) {
    match left_by {
        LeftBy::Stash => (IconName::ArchiveRestore, "Restoring", "your stash".into()),
        LeftBy::CherryPick(copying) => (
            IconName::GitCommitHorizontal,
            "Picking",
            copying.picked.sha.clone(),
        ),
        LeftBy::Revert(undone) => (IconName::Undo2, "Reverting", undone.sha.clone()),
        LeftBy::Unknown => (IconName::GitMerge, "Settling", "conflicts".into()),
    }
}

/// The whole of it by turns of words and branches, as in "Merging", "side", "into", "main", where
/// `branch` is the one checked out.
pub(super) fn title(in_progress: &InProgress, branch: SharedString) -> [SharedString; 4] {
    match in_progress {
        InProgress::Merge(merging) => [
            "Merging".into(),
            merging.from.clone(),
            "into".into(),
            branch,
        ],
        InProgress::Rebase(rebasing) => [
            "Rebasing".into(),
            branch,
            "onto".into(),
            rebasing.onto.clone(),
        ],
        InProgress::Settling(settling) => {
            let (_, doing, name) = settling_words(&settling.left_by);
            [doing.into(), name, "on".into(), branch]
        }
    }
}
