//! What Git allows in each of a few named worktree states, as a table both Git backends are
//! checked against, with how each backend is put in each state.
//!
//! Every cell was read off real Git: the git crate's tests run the table on repositories built
//! from [`State::recipe`], so a cell that's wrong fails there. Where `Changes` has a rule for an
//! action, the rule must agree with the cell, which is how a wrong rule fails too.

use super::fake_git::{BeforeRebase, ConflictStages, FakeWorktree, SetAside};
use crate::{
    Changes, Checkout, Copying, FileStatus, GitBackend, InProgress, LeftBy, Merging, Picked,
    Rebasing, Replayed, Repository, Restore, Staging, Version,
};

/// A worktree partway through something, or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Clean,
    /// Merging `side`, which changed the same line as `main`.
    ConflictsLeft,
    /// The same merge, with the conflicted file fixed and staged.
    ConflictsResolved,
    /// A stash popped over a commit that changed the same line, with no merge.
    StashPopConflicts,
    /// The same stash, with the conflicted file settled as the commit has it.
    StashPopSettled,
    /// Copying `side`'s commit, which changed the same line as `main`.
    PickStopped,
    /// The same copy, with the conflicted file fixed and staged.
    PickResolved,
    /// HEAD on `main`'s commit, on no branch.
    Detached,
    /// Rebasing `main`'s commit onto `side`, which changed the same line.
    RebaseStopped,
    /// The same rebase, with the conflicted file fixed and staged.
    RebaseResolved,
}

/// What a state has left to finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfinished {
    Nothing,
    Merge,
    Rebase,
    Settling,
}

/// A Git write tried in each state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Commit,
    Stash,
    /// Applies the newest stash.
    RestoreStash,
    /// Switches to `side`, on another commit.
    SwitchBranch,
    /// Switches to a new branch at HEAD.
    NewBranch,
    AddWorktree,
    /// Adds a worktree in a folder that has a file in it already.
    AddWorktreeInFullFolder,
    /// Merges `main`, which brings in nothing.
    Merge,
    AbortMerge,
    ContinueRebase,
    AbortRebase,
}

/// What Git does with an action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Allowed,
    Refused,
    /// Git allows it, but Tarkka doesn't offer it: a stash, which would drop a merge, a new
    /// branch with a stash's conflicts left, which Switch branch doesn't tell apart from another,
    /// and a commit or a stash partway through a rebase, which Continue is for.
    NotOffered,
}

use Action::*;
use Outcome::{Allowed as Y, NotOffered as Tarkka, Refused as N};
use State::*;

pub const ACTIONS: [Action; 11] = [
    Commit,
    Stash,
    RestoreStash,
    SwitchBranch,
    NewBranch,
    AddWorktree,
    AddWorktreeInFullFolder,
    Merge,
    AbortMerge,
    ContinueRebase,
    AbortRebase,
];

/// Each state's outcome for each of [`ACTIONS`], in order.
#[rustfmt::skip]
pub const TABLE: [(State, [Outcome; 11]); 10] = [
    //                  commit  stash   restore switch new     worktree full merge abort continue abort
    //                                                                              merge rebase   rebase
    (Clean,             [N,     N,      Y,      Y,     Y,      Y,       N,   Y,    N,    N,       N]),
    (ConflictsLeft,     [N,     N,      N,      N,     N,      Y,       N,   N,    Y,    N,       N]),
    (ConflictsResolved, [Y,     Tarkka, Y,      N,     N,      Y,       N,   N,    Y,    N,       N]),
    (StashPopConflicts, [N,     N,      N,      N,     Tarkka, Y,       N,   N,    N,    N,       N]),
    (StashPopSettled,   [N,     N,      Y,      Y,     Y,      Y,       N,   Y,    N,    N,       N]),
    (PickStopped,       [N,     N,      N,      N,     N,      Y,       N,   N,    N,    N,       N]),
    (PickResolved,      [Y,     Tarkka, Y,      N,     N,      Y,       N,   N,    N,    N,       N]),
    (Detached,          [N,     N,      Y,      Y,     Y,      Y,       N,   Y,    N,    N,       N]),
    (RebaseStopped,     [N,     N,      N,      N,     N,      Y,       N,   N,    N,    N,       Y]),
    (RebaseResolved,    [Tarkka, Tarkka, Y,     N,     N,      Y,       N,   N,    N,    Y,       Y]),
];

/// A step in a state's recipe, run in a new repository on `main`.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    /// Writes a file in the main worktree.
    Write(&'static str, &'static str),
    /// Runs Git, which succeeds.
    Git(&'static [&'static str]),
    /// Runs Git, which stops on conflicts.
    Stops(&'static [&'static str]),
}

const POPPED: &[Step] = &[
    Step::Write("f.txt", "popped\n"),
    Step::Git(&["stash", "push", "-q", "-m", "Conflicting"]),
    Step::Write("f.txt", "moved on\n"),
    Step::Git(&["commit", "-q", "-am", "moved on"]),
    Step::Stops(&["stash", "pop", "-q"]),
];

const CONFLICTED: &str = "<<<<<<< HEAD\nmain\n=======\nside\n>>>>>>> side\n";
const CONFLICTED_REBASE: &str = "<<<<<<< HEAD\nside\n=======\nmain\n>>>>>>> main\n";

impl State {
    pub const ALL: [State; 10] = [
        Clean,
        ConflictsLeft,
        ConflictsResolved,
        StashPopConflicts,
        StashPopSettled,
        PickStopped,
        PickResolved,
        Detached,
        RebaseStopped,
        RebaseResolved,
    ];

    /// The Git commands that make this state. Every state starts on `main`, which with `side`
    /// changed `f.txt` from one commit, and with a stash that changes `other.txt`.
    pub fn recipe(self) -> Vec<Step> {
        use Step::{Git, Stops, Write};
        let mut steps = vec![
            Write("f.txt", "base\n"),
            Write("other.txt", "other\n"),
            Write("full/left-behind", ""),
            Git(&["add", "-A"]),
            Git(&["commit", "-q", "-m", "base"]),
            Git(&["switch", "-q", "-c", "side"]),
            Write("f.txt", "side\n"),
            Git(&["commit", "-q", "-am", "side"]),
            Git(&["switch", "-q", "main"]),
            Write("f.txt", "main\n"),
            Git(&["commit", "-q", "-am", "main"]),
            Write("other.txt", "stashed\n"),
            Git(&["stash", "push", "-q", "-m", "Kept"]),
        ];
        if let StashPopConflicts | StashPopSettled = self {
            steps.extend_from_slice(POPPED);
        }
        steps.extend_from_slice(match self {
            Clean | StashPopConflicts => &[],
            ConflictsLeft => &[Stops(&["merge", "-q", "side"])],
            ConflictsResolved => &[
                Stops(&["merge", "-q", "side"]),
                Write("f.txt", "both\n"),
                Git(&["add", "f.txt"]),
            ],
            StashPopSettled => &[Write("f.txt", "moved on\n"), Git(&["add", "f.txt"])],
            PickStopped => &[Stops(&["cherry-pick", "side"])],
            PickResolved => &[
                Stops(&["cherry-pick", "side"]),
                Write("f.txt", "both\n"),
                Git(&["add", "f.txt"]),
            ],
            Detached => &[Git(&["switch", "-q", "--detach", "main"])],
            RebaseStopped => &[Stops(&["rebase", "-q", "side"])],
            RebaseResolved => &[
                Stops(&["rebase", "-q", "side"]),
                Write("f.txt", "both\n"),
                Git(&["add", "f.txt"]),
            ],
        });
        steps
    }

    /// What the state's changes read as: each uncommitted file's path, status and staging, and
    /// what's left to finish. Both backends must read it so.
    pub fn reads_as(self) -> (&'static [(&'static str, FileStatus, Staging)], Unfinished) {
        let conflicted = &[("f.txt", FileStatus::Conflicted, Staging::Unstaged)];
        let resolved = &[("f.txt", FileStatus::Modified, Staging::Staged)];
        match self {
            Clean | Detached => (&[], Unfinished::Nothing),
            ConflictsLeft => (conflicted, Unfinished::Merge),
            ConflictsResolved => (resolved, Unfinished::Merge),
            StashPopConflicts => (conflicted, Unfinished::Settling),
            StashPopSettled => (&[], Unfinished::Settling),
            PickStopped => (conflicted, Unfinished::Settling),
            PickResolved => (resolved, Unfinished::Settling),
            RebaseStopped => (conflicted, Unfinished::Rebase),
            RebaseResolved => (resolved, Unfinished::Rebase),
        }
    }

    /// The file that conflicted as the index holds it, whether its conflict is left or settled:
    /// what both sides started from, ours, then theirs.
    pub fn sides(self) -> Option<[&'static str; 3]> {
        match self {
            ConflictsLeft | ConflictsResolved | PickStopped | PickResolved => {
                Some(["base\n", "main\n", "side\n"])
            }
            StashPopConflicts | StashPopSettled => Some(["main\n", "moved on\n", "popped\n"]),
            // A rebase replays the branch's commit onto the other, so ours is what it's onto.
            RebaseStopped | RebaseResolved => Some(["base\n", "side\n", "main\n"]),
            Clean | Detached => None,
        }
    }

    /// The same state in FakeGit's terms: the worktree's files, index and HEAD, and its stashes,
    /// newest first, by message.
    pub(crate) fn seed(self) -> (FakeWorktree, Vec<(&'static str, Vec<SetAside>)>) {
        let text = |text: &str| Version::Text(text.into());
        let committed = |f: &str| {
            let files = [
                ("f.txt", f),
                ("other.txt", "other\n"),
                ("full/left-behind", ""),
            ];
            files.map(|(path, it)| (path.into(), text(it))).into()
        };
        let mut worktree = FakeWorktree {
            head: committed("main\n"),
            index: committed("main\n"),
            disk: committed("main\n"),
            ..FakeWorktree::default()
        };
        let stashed = |path: &str, base, disk| SetAside {
            path: path.into(),
            base: Some(text(base)),
            index: Some(text(base)),
            disk: Some(text(disk)),
        };
        let kept = vec![stashed("other.txt", "other\n", "stashed\n")];
        let mut stashes = vec![("Kept", kept)];
        let merging = Some(InProgress::Merge(Merging {
            joins: ["main".into(), "side".into()],
            from: "side".into(),
            message: "Merge branch 'side'".into(),
            conflicted: Vec::new(),
        }));
        let conflicts = self.sides().map(|[base, _, theirs]| {
            let left = ConflictStages {
                base: text(base),
                theirs: text(theirs),
                on_disk: text(match self {
                    RebaseStopped | RebaseResolved => CONFLICTED_REBASE,
                    _ => CONFLICTED,
                }),
            };
            ("f.txt".into(), left)
        });
        let files = match self {
            ConflictsResolved | StashPopSettled | RebaseResolved | PickResolved => {
                &mut worktree.settled
            }
            _ => &mut worktree.conflicts,
        };
        files.extend(conflicts);
        let rebasing = Some(InProgress::Rebase(Rebasing {
            joins: ["main".into(), "side".into()],
            onto: "side".into(),
            commits: vec![Replayed {
                sha: "0000000".into(),
                title: "main".into(),
            }],
            step: 1,
            message: "main".into(),
            conflicted: Vec::new(),
        }));
        // A rebase starts from the commit it's onto, and keeps the branch's own to go back to.
        let mut rebase = |f: &str, index: &str| {
            worktree.before_rebase = Some(BeforeRebase {
                files: committed("main\n"),
                ..BeforeRebase::default()
            });
            worktree.head = committed("side\n");
            worktree.index = committed(index);
            worktree.disk = committed(f);
            worktree.in_progress = rebasing.clone();
        };
        match self {
            RebaseStopped => rebase(CONFLICTED_REBASE, "side\n"),
            RebaseResolved => rebase("both\n", "both\n"),
            _ => {}
        }
        match self {
            Clean | Detached | RebaseStopped | RebaseResolved => {}
            ConflictsLeft => {
                worktree.disk.insert("f.txt".into(), text(CONFLICTED));
                worktree.in_progress = merging;
            }
            ConflictsResolved => {
                worktree.disk.insert("f.txt".into(), text("both\n"));
                worktree.index.insert("f.txt".into(), text("both\n"));
                worktree.in_progress = merging;
            }
            PickStopped | PickResolved => {
                let resolved = self == PickResolved;
                let on_disk = if resolved { "both\n" } else { CONFLICTED };
                worktree.disk.insert("f.txt".into(), text(on_disk));
                if resolved {
                    worktree.index.insert("f.txt".into(), text(on_disk));
                }
                worktree.leave_conflicts(LeftBy::CherryPick(Copying {
                    picked: Picked {
                        sha: "0000000".into(),
                        message: "side".into(),
                    },
                    more_follow: false,
                    was_empty: false,
                }));
            }
            StashPopConflicts | StashPopSettled => {
                let on_disk = match self {
                    StashPopSettled => "moved on\n",
                    _ => CONFLICTED,
                };
                worktree.head.insert("f.txt".into(), text("moved on\n"));
                worktree.index.insert("f.txt".into(), text("moved on\n"));
                worktree.disk.insert("f.txt".into(), text(on_disk));
                worktree.leave_conflicts(LeftBy::Stash);
                let popped = stashed("f.txt", "main\n", "popped\n");
                stashes.insert(0, ("Conflicting", vec![popped]));
            }
        }
        (worktree, stashes)
    }
}

impl Action {
    /// The rule in `Changes` that says whether Git allows this, if there is one.
    pub fn rule(self) -> Option<fn(&Changes) -> bool> {
        match self {
            Commit => Some(Changes::can_commit),
            ContinueRebase => Some(Changes::can_continue_rebase),
            AbortRebase => Some(Changes::can_abort_rebase),
            Stash => Some(Changes::can_stash),
            RestoreStash => Some(Changes::can_apply_stash),
            SwitchBranch => Some(Changes::can_switch),
            NewBranch => Some(Changes::can_start_branch),
            Merge => Some(Changes::can_merge),
            AbortMerge => Some(Changes::can_abort_merge),
            AddWorktree | AddWorktreeInFullFolder => None,
        }
    }

    /// What says whether Tarkka offers this, where it's stricter than the rule.
    pub fn offered(self) -> Option<fn(&Changes) -> bool> {
        match self {
            Commit => Some(Changes::offers_commit),
            Stash => Some(Changes::offers_stash),
            NewBranch => Some(Changes::can_switch),
            _ => self.rule(),
        }
    }

    /// Tries this in the worktree at `worktree`, whose `changes` and `repository` were just read.
    pub fn run(
        self,
        backend: &dyn GitBackend,
        worktree: &std::path::Path,
        changes: &Changes,
        repository: &Repository,
    ) -> anyhow::Result<()> {
        use crate::Trust::Trusted;
        let new = |name: &str| Checkout::New(name.into());
        match self {
            Commit => backend.commit(worktree, Trusted, "Commit from the table"),
            Stash => backend.stash(worktree, Trusted, "Stash from the table"),
            RestoreStash => {
                let newest = &changes.stashes[0].sha;
                backend
                    .restore_stash(worktree, Trusted, newest, Restore::Apply)
                    .map(drop)
            }
            SwitchBranch => {
                let side = Checkout::Existing("side".into());
                backend.check_out(worktree, Trusted, &side)
            }
            NewBranch => backend.check_out(worktree, Trusted, &new("table/new")),
            AddWorktree => {
                let folder = repository.worktree_folder("table/added", None);
                let added = backend.add_worktree(worktree, Trusted, &folder, &new("table/added"));
                added.map(drop)
            }
            AddWorktreeInFullFolder => {
                let folder = worktree.join("full");
                let added = backend.add_worktree(worktree, Trusted, &folder, &new("table/full"));
                added.map(drop)
            }
            Merge => backend.merge(worktree, Trusted, "main").map(drop),
            AbortMerge => backend.abort_merge(worktree, Trusted),
            ContinueRebase => backend.continue_rebase(worktree, Trusted).map(drop),
            AbortRebase => backend.abort_rebase(worktree, Trusted),
        }
    }
}
