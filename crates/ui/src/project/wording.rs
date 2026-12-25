//! What the project's views call a merge or a rebase that's left to finish.

use components::IconName;
use gpui::SharedString;
use model::InProgress;

pub(super) struct Wording {
    pub icon: IconName,
    /// Goes before `name`, as in "Rebasing onto main".
    pub doing: &'static str,
    /// The branch being merged in, or the one a rebase puts its commits on.
    pub name: SharedString,
    /// Which commit a rebase stopped on, as in "Commit 1 of 3", and its title.
    pub stopped: Option<[String; 2]>,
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
    pub fn of(in_progress: &InProgress) -> Self {
        match in_progress {
            InProgress::Merge(merging) => Self {
                icon: IconName::GitMerge,
                doing: "Merging",
                name: merging.from.clone(),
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
                stopped: Some([
                    rebasing.place(),
                    rebasing
                        .message
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                ]),
                ready: "Ready to continue",
                finish: "Continue rebase",
                finishing: "Continuing…",
                last_step: match rebasing.is_last() {
                    true => ["Finish rebase", "Finish"],
                    false => ["Continue rebase", "Continue"],
                },
                deleted: "Deleted in this commit",
            },
        }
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
    }
}
