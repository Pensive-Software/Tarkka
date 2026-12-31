//! The ferry company's project: its history, and four worktrees, the main one with work that isn't
//! committed yet.

use std::{collections::HashMap, path::PathBuf, time::Duration};

use super::{
    ROOT,
    files::{self, on_main},
    open, repository as on_forge,
};
use crate::{
    Base, Branch, Head, Identity, RemoteBranch, Repository, Tracking, Upstream, Worktree,
    fixtures::{
        DAY, HOUR, MINUTE, as_of,
        fake_git::{FakeWorktree, Tree},
        trust_key,
    },
};

const MAIN: &str = "main";

/// The commits on `main`, oldest first, each with where the files it adds are.
const HISTORY: [(&str, &str, &[&str]); 8] = [
    (
        "1f0c9ab",
        "App: Show the timetable",
        &[
            ".gitignore",
            ".tarkka",
            "Cargo.toml",
            "README.md",
            "crates/app",
        ],
    ),
    (
        "7d42e61",
        "Accounts: Add tax to a price",
        &["crates/accounts"],
    ),
    (
        "b3385fc",
        "Freight: Weigh trucks before they board",
        &["crates/freight"],
    ),
    (
        "e90a417",
        "Berths: Keep track of who ties up where",
        &["crates/berths"],
    ),
    (
        "29cc8d5",
        "Rota: Let people take open shifts",
        &["crates/rota"],
    ),
    (
        "c61b7f2",
        "Weather: Stay in the harbor when it blows too hard",
        &["crates/weather"],
    ),
    (
        "5a07d3e",
        "Signs: Say how late a boat is",
        &["crates/signs"],
    ),
    (
        "84fe21b",
        "Kiosk: Take card payments",
        &["crates/kiosk", "docs"],
    ),
];

/// The pull request the main worktree is on.
const SIGNS: Checkout = Checkout {
    pull: 403,
    sha: "3e9b6d0",
    folder: ROOT,
    changed: 10 * MINUTE,
};

/// The others that are checked out.
const LINKED: [Checkout; 3] = [
    Checkout {
        pull: 412,
        sha: "d17ac48",
        folder: "~/code/ferry-wt/payment-retries",
        changed: HOUR,
    },
    Checkout {
        pull: 401,
        sha: "60b2f9e",
        folder: "~/code/ferry-wt/sail-by-the-gusts",
        changed: 30 * HOUR,
    },
    Checkout {
        pull: 396,
        sha: "f4581c7",
        folder: "~/code/ferry-wt/whole-tonnes",
        changed: 5 * DAY,
    },
];

/// A worktree on a pull request's branch, which has one commit.
struct Checkout {
    pull: usize,
    sha: &'static str,
    folder: &'static str,
    /// How many seconds ago.
    changed: u64,
}

impl Checkout {
    fn branch(&self) -> String {
        let open = open();
        let pull = open.get(self.pull).expect("it's one of the samples");
        pull.head.to_string()
    }

    fn worktree(&self) -> Worktree {
        Worktree {
            path: self.folder.into(),
            head: Head::Branch(self.branch().into()),
            last_change: as_of() - Duration::from_secs(self.changed),
            // `FakeGit` counts both when it reads the repository.
            uncommitted: 0,
            commits_only_here: 0,
        }
    }

    /// Its files, with nothing uncommitted and everything pushed.
    fn state(&self) -> FakeWorktree {
        let open = open();
        let pull = open.get(self.pull).expect("it's one of the samples");
        let mut state = branched_off_main();
        let (_, changed) = files::trees(self.pull);
        commit(&mut state, self.sha, &pull.title, changed);
        state.commits[0].commit.pushed = true;
        state
    }
}

pub(super) fn repository() -> Repository {
    let pulls = open().open;
    let pushed = |branch: &str, at| RemoteBranch::new("origin", branch, at);
    let main_moved = as_of() - Duration::from_secs(9 * DAY);
    let branch = |name: String, ago, upstream| Branch {
        name: name.into(),
        last_commit: as_of() - Duration::from_secs(ago),
        upstream,
    };
    let up_to_date = Tracking::Counts {
        ahead: 0,
        behind: 0,
    };
    Repository {
        root: ROOT.into(),
        worktrees: [SIGNS]
            .iter()
            .chain(&LINKED)
            .map(Checkout::worktree)
            .collect(),
        branches: vec![
            branch(SIGNS.branch(), SIGNS.changed, None),
            branch(MAIN.into(), 9 * DAY, Some(up_to_date)),
        ],
        remote_branches: [pushed(MAIN, main_moved)]
            .into_iter()
            .chain(pulls.iter().map(|pull| pushed(&pull.head, pull.pushed)))
            .collect(),
        identity: Identity {
            remotes: vec![on_forge().remote],
            first_commits: vec![HISTORY[0].0.into()],
            ..Identity::default()
        },
        trust_key: Some(trust_key(ROOT)),
    }
}

/// Each worktree's files and commits, by its folder.
pub(super) fn worktrees() -> HashMap<PathBuf, FakeWorktree> {
    let linked = LINKED.iter().map(|it| (it.folder.into(), it.state()));
    linked.chain([(ROOT.into(), in_progress())]).collect()
}

/// On [`SIGNS`], with a commit that isn't pushed and three files that aren't committed.
fn in_progress() -> FakeWorktree {
    let mut state = SIGNS.state();
    let title = "Signs: Take turns between the languages";
    commit(&mut state, "a8d05c3", title, files::turns());
    state.disk.extend(files::working());
    let staged = ["crates/signs/src/turns.rs".into()];
    state.set_staged(&staged, true).expect("it's on disk");
    state
}

fn branched_off_main() -> FakeWorktree {
    let mut state = FakeWorktree::default();
    for (sha, title, folders) in HISTORY {
        let mut added = on_main();
        added.retain(|path, _| folders.iter().any(|folder| path.starts_with(folder)));
        commit(&mut state, sha, title, added);
    }
    for it in &mut state.commits {
        it.commit.pushed = true;
    }
    state.earlier = std::mem::take(&mut state.commits);
    state.base = Some(Base {
        branch: MAIN.into(),
        named: false,
    });
    state.upstream = Some(Upstream {
        remote: "origin".into(),
        behind: 0,
    });
    state
}

/// Writes `files` and commits them.
fn commit(state: &mut FakeWorktree, sha: &'static str, title: &str, files: Tree) {
    state.disk.extend(files.clone());
    state.index.extend(files);
    let made = state.commit(sha.into(), title);
    made.expect("it changes a file");
}
