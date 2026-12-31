//! The ferry company's project: its history, and four worktrees, the main one with work that isn't
//! committed yet.

use std::{collections::HashMap, path::PathBuf, time::Duration};

use model::{
    Branch, Head, Identity, RemoteBranch, Repository, Tracking, Worktree,
    fixtures::{ProjectCommit, ProjectWorktree, Tree, as_of, trust_key},
};

use super::{
    ROOT,
    files::{self, on_main},
    open, repository as on_forge,
};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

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
    fn files(&self) -> ProjectWorktree {
        let open = open();
        let pull = open.get(self.pull).expect("it's one of the samples");
        let (_, changed) = files::trees(self.pull);
        ProjectWorktree {
            base: MAIN,
            earlier: HISTORY.map(adding).into(),
            commits: vec![pushed(self.sha, &pull.title, changed)],
            uncommitted: Tree::new(),
            staged: Vec::new(),
        }
    }
}

pub(super) fn repository() -> Repository {
    let pulls = open().open;
    let on_origin = |branch: &str, at| RemoteBranch::new("origin", branch, at);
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
        remote_branches: [on_origin(MAIN, main_moved)]
            .into_iter()
            .chain(pulls.iter().map(|pull| on_origin(&pull.head, pull.pushed)))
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
pub(super) fn worktrees() -> HashMap<PathBuf, ProjectWorktree> {
    let linked = LINKED.iter().map(|it| (it.folder.into(), it.files()));
    linked.chain([(ROOT.into(), in_progress())]).collect()
}

/// On [`SIGNS`], with a commit that isn't pushed and three files that aren't committed.
fn in_progress() -> ProjectWorktree {
    let mut worktree = SIGNS.files();
    let title = "Signs: Take turns between the languages";
    worktree.commits.push(ProjectCommit {
        pushed: false,
        ..pushed("a8d05c3", title, files::turns())
    });
    worktree.uncommitted = files::working();
    worktree.staged = vec!["crates/signs/src/turns.rs".into()];
    worktree
}

/// The commit of [`HISTORY`] that adds the files in `folders`.
fn adding((sha, title, folders): (&'static str, &str, &[&str])) -> ProjectCommit {
    let mut added = on_main();
    added.retain(|path, _| folders.iter().any(|folder| path.starts_with(folder)));
    pushed(sha, title, added)
}

fn pushed(sha: &'static str, title: &str, files: Tree) -> ProjectCommit {
    ProjectCommit {
        sha,
        title: title.into(),
        files,
        pushed: true,
    }
}
