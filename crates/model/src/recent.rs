//! The projects and open tabs Tarkka remembers between launches, and the backend that keeps them.

use std::{fmt::Debug, path::PathBuf, time::SystemTime};

use anyhow::Result;
use gpui::SharedString;
use serde::{Deserialize, Serialize};

/// A project as remembered: its repository, the worktree last shown, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentProject {
    /// The repository's main worktree.
    pub root: PathBuf,
    pub worktree: PathBuf,
    pub opened: SystemTime,
}

/// The tabs open in a worktree's main view, and the panel beside them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTabs {
    #[serde(default)]
    pub unpicked: Unpicked,
    #[serde(default)]
    pub panel: OpenPanel,
    /// The left or top half's, or the only ones.
    pub first: TabRow,
    pub split: Option<TabSplit>,
}

/// Why the main view shows no file the user picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unpicked {
    /// There's no reason to, so it shows the selected tab if there is one.
    #[default]
    // Tarkka 0.1.5 wrote this for a page, which wasn't among the tabs.
    #[serde(alias = "left_on_page")]
    Nothing,
    /// The user closed every tab.
    ClosedAll,
    /// The README opened by itself. The changes take its place once their panel shows.
    OnReadme,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenPanel {
    #[default]
    Files,
    Changes,
    PullRequests,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OpenTab {
    /// An uncommitted one, relative to the worktree.
    File(PathBuf),
    Page {
        page: PageOf,
    },
}

/// What a page shows every change of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageOf {
    Uncommitted,
    /// By its SHA in full.
    Commit(SharedString),
}

/// A row of tabs. Each index is into `tabs`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabRow {
    #[serde(rename = "files")]
    pub tabs: Vec<OpenTab>,
    /// The one used last.
    pub selected: Option<usize>,
    /// The one the next file opened takes the place of.
    pub preview: Option<usize>,
    /// The Markdown files that show as a page rather than as text.
    #[serde(default)]
    pub pages: Vec<usize>,
    /// The ones whose text and page both show.
    #[serde(default)]
    pub side_by_side: Vec<usize>,
}

/// The right or bottom half of a split main view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSplit {
    /// Whether it's below the other half, rather than beside it.
    pub down: bool,
    /// Whether it was used last.
    pub used: bool,
    /// How much of the main view the first half takes.
    pub first_percent: u8,
    pub second: TabRow,
}

/// The tabs remembered for the worktree at a path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorktreeTabs {
    pub worktree: PathBuf,
    pub tabs: OpenTabs,
}

pub trait RecentBackend: Send + Sync + Debug {
    /// The projects last written, most recent first. Leaves out each one whose root is gone, and
    /// reads as empty before anything is written.
    fn read(&self) -> Result<Vec<RecentProject>>;
    /// Replaces the projects remembered with `projects`, each one's time kept to the second.
    fn write(&self, projects: &[RecentProject]) -> Result<()>;
    /// The tabs last written, in the order written, and empty before anything is.
    fn read_tabs(&self) -> Result<Vec<WorktreeTabs>>;
    /// Replaces the tabs remembered with `tabs`.
    fn write_tabs(&self, tabs: &[WorktreeTabs]) -> Result<()>;
}
