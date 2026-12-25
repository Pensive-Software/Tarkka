//! The commits on the dotfiles sample's work-setup branch, for a rebase onto main, which stops at
//! the first and the last of them.

use super::{Incoming, work_setup};
use crate::Version;

/// A commit on a branch, and each file it changes as it has it.
#[derive(Clone, Debug)]
pub struct BranchCommit {
    pub message: &'static str,
    pub files: Vec<(&'static str, String)>,
}

/// The branch's commits, oldest first. Main changed the email and the lines of `.tmux.conf` too.
/// What the second commit changes goes on top of main's as it is.
pub fn work_setup_commits() -> Vec<BranchCommit> {
    let files = work_setup();
    let started_as = |path: &str| {
        let mut files = files.iter();
        let file = files.find(|it| it.path.as_os_str() == path);
        match file {
            Some(Incoming {
                base: Version::Text(text),
                ..
            }) => text.clone(),
            _ => panic!("{path} is text on both branches"),
        }
    };
    let email = started_as(".gitconfig").replace("sam@example.com", "sam@work.example");
    let aliases = format!("{email}    co = checkout\n    last = log -1 HEAD\n");
    let history = started_as(".tmux.conf").replace("\nbind", "\nset -g history-limit 50000\nbind");
    let signers = "sam@work.example ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExample\n";
    vec![
        BranchCommit {
            message: "Use the work email",
            files: vec![
                (".gitconfig", email),
                (".config/git/allowed_signers", signers.to_owned()),
            ],
        },
        BranchCommit {
            message: "Add git aliases",
            files: vec![(".gitconfig", aliases)],
        },
        BranchCommit {
            message: "Keep more history\n\nThe default forgets what a long build printed.",
            files: vec![(".tmux.conf", history)],
        },
    ]
}
