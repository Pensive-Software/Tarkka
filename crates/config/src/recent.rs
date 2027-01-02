//! A `RecentBackend` for two files in the state folder: `recent.toml`, which lists the projects
//! opened, and `tabs.toml`, which lists the tabs open in each worktree. They're apart so a mistake in
//! one doesn't lose the other.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use anyhow::Result;
use disk::replace_file;
use etcetera::BaseStrategy;
use model::{RecentBackend, RecentProject, WorktreeTabs};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::FOLDER;

#[derive(Debug)]
pub struct RecentFiles {
    folder: PathBuf,
}

impl RecentFiles {
    /// In `~/.local/state/tarkka` on Linux and macOS, and `%APPDATA%\Tarkka` on Windows, which
    /// has no state folder. `None` when there's no home folder.
    pub fn find() -> Option<Self> {
        let base = etcetera::choose_base_strategy().ok()?;
        let folder = base.state_dir().unwrap_or_else(|| base.data_dir());
        Some(Self::new(folder.join(FOLDER)))
    }

    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn projects_path(&self) -> PathBuf {
        self.folder.join("recent.toml")
    }

    fn tabs_path(&self) -> PathBuf {
        self.folder.join("tabs.toml")
    }
}

#[derive(Default, Serialize, Deserialize)]
struct ProjectsFile {
    #[serde(default, rename = "project")]
    projects: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    root: PathBuf,
    worktree: PathBuf,
    /// Seconds since 1970.
    opened: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct TabsFile<T> {
    #[serde(default, rename = "worktree")]
    worktrees: Vec<T>,
}

/// Empty when there's no file at `path`.
fn read_toml<T: Default + DeserializeOwned>(path: &Path) -> Result<T> {
    match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        text => Ok(toml::from_str(&text?)?),
    }
}

impl RecentBackend for RecentFiles {
    fn read(&self) -> Result<Vec<RecentProject>> {
        let file: ProjectsFile = read_toml(&self.projects_path())?;
        let mut projects: Vec<_> = file
            .projects
            .into_iter()
            .filter(|entry| entry.root.is_dir())
            .map(|entry| RecentProject {
                root: entry.root,
                worktree: entry.worktree,
                opened: SystemTime::UNIX_EPOCH + Duration::from_secs(entry.opened),
            })
            .collect();
        projects.sort_by_key(|project| std::cmp::Reverse(project.opened));
        Ok(projects)
    }

    fn write(&self, projects: &[RecentProject]) -> Result<()> {
        let projects = projects
            .iter()
            .map(|project| Entry {
                root: project.root.clone(),
                worktree: project.worktree.clone(),
                opened: project
                    .opened
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs(),
            })
            .collect();
        let text = toml::to_string(&ProjectsFile { projects })?;
        replace_file(&self.projects_path(), &text)
    }

    fn read_tabs(&self) -> Result<Vec<WorktreeTabs>> {
        let file: TabsFile<toml::Table> = read_toml(&self.tabs_path())?;
        // One that can't be read, such as a newer Tarkka's, mustn't lose the others.
        let read = file
            .worktrees
            .into_iter()
            .filter_map(|it| it.try_into().ok());
        Ok(read.collect())
    }

    fn write_tabs(&self, tabs: &[WorktreeTabs]) -> Result<()> {
        // TOML has no way to write a path that isn't Unicode, and one would fail the whole file.
        let written = tabs.iter().filter(|it| it.worktree.to_str().is_some());
        let worktrees: Vec<_> = written.collect();
        let text = toml::to_string(&TabsFile { worktrees })?;
        replace_file(&self.tabs_path(), &text)
    }
}

#[cfg(test)]
mod tests;
