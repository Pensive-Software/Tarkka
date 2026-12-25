//! The dotfiles sample's work-setup branch, whose merge stops on conflicts: each file it brings
//! in, as both branches have it and as Git leaves it on disk.

use std::path::PathBuf;

use crate::{ConflictSide, Version, taking};

/// The branch that conflicts with main in [`super::DOTFILES_ROOT`].
pub const WORK_SETUP: &str = "work-setup";

/// A file a merge changes.
#[derive(Clone, Debug)]
pub struct Incoming {
    pub path: PathBuf,
    /// What both branches started from.
    pub base: Version,
    pub ours: Version,
    pub theirs: Version,
    /// What the merge leaves on disk.
    pub merged: Version,
    pub conflicted: bool,
}

/// What merging [`WORK_SETUP`] brings in, in the order Git lists it: two files it merges cleanly,
/// one with two conflicts, one with one, and one that work-setup deleted and main changed.
pub fn work_setup() -> Vec<Incoming> {
    let text = |text: &str| Version::Text(text.to_owned());
    vec![
        Incoming::clean(
            ".config/ghostty/config",
            Version::Missing,
            text("theme = dusk\nfont-size = 14\n"),
        ),
        Incoming::conflicted(".gitconfig", GITCONFIG),
        Incoming::conflicted(".tmux.conf", TMUX_CONF),
        Incoming {
            path: ".wezterm.lua".into(),
            base: text("return {\n  font_size = 13,\n}\n"),
            ours: text("return {\n  font_size = 14,\n}\n"),
            theirs: Version::Missing,
            merged: text("return {\n  font_size = 14,\n}\n"),
            conflicted: true,
        },
        Incoming::clean(
            "Brewfile",
            text("brew \"neovim\"\nbrew \"tmux\"\n"),
            text("brew \"neovim\"\nbrew \"tmux\"\ncask \"ghostty\"\n"),
        ),
    ]
}

/// A picture both branches changed, which Git can't merge, so it leaves ours on disk.
pub fn icon() -> Incoming {
    let picture = |bytes: &[u8]| Version::Binary(bytes.into());
    let ours = picture(include_bytes!("pictures/ours.png"));
    Incoming {
        path: "icon.png".into(),
        base: picture(include_bytes!("pictures/base.png")),
        merged: ours.clone(),
        ours,
        theirs: picture(include_bytes!("pictures/theirs.png")),
        conflicted: true,
    }
}

impl Incoming {
    /// A file only the branch coming in changed.
    fn clean(path: &str, ours: Version, theirs: Version) -> Self {
        Self {
            path: path.into(),
            base: ours.clone(),
            ours,
            merged: theirs.clone(),
            theirs,
            conflicted: false,
        }
    }

    /// A file both changed, from its `text` with what they started from in each conflict, which
    /// Git leaves out unless it's asked to.
    fn conflicted(path: &str, text: &str) -> Self {
        let side = |side| Version::Text(taking(&text.into(), side));
        let mut in_base = false;
        let shown = text.split_inclusive('\n').filter(|line| {
            in_base = line.starts_with("|||||||") || in_base && !line.starts_with("=======");
            !in_base
        });
        Self {
            path: path.into(),
            base: side(ConflictSide::Base),
            ours: side(ConflictSide::Ours),
            theirs: side(ConflictSide::Theirs),
            merged: Version::Text(shown.collect()),
            conflicted: true,
        }
    }
}

const GITCONFIG: &str = "\
[user]
    name = Sam Doe
<<<<<<< HEAD
    email = sam@home.example
|||||||
    email = sam@example.com
=======
    email = sam@work.example
>>>>>>> work-setup
[init]
    defaultBranch = main
[push]
    autoSetupRemote = true
[pull]
<<<<<<< HEAD
    rebase = true
|||||||
    rebase = false
=======
    ff = only
>>>>>>> work-setup
[alias]
    st = status --short
";

const TMUX_CONF: &str = "\
# Number windows from 1, like the keyboard.
set -g base-index 1
<<<<<<< HEAD
set -g mouse on
|||||||
=======
set -g history-limit 50000
>>>>>>> work-setup
bind r source-file ~/.tmux.conf
";
