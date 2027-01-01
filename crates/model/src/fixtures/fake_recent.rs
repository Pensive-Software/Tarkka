//! A `RecentBackend` that keeps what it's given in memory instead of in files.

use std::sync::Mutex;

use anyhow::Result;

use crate::{RecentBackend, RecentProject, WorktreeTabs};

/// It has no folders to check, so it never leaves out a project or a worktree that's gone.
#[derive(Debug, Default)]
pub struct FakeRecent {
    projects: Mutex<Vec<RecentProject>>,
    tabs: Mutex<Vec<WorktreeTabs>>,
}

impl FakeRecent {
    /// Remembering `projects`, as a launch before wrote them.
    pub fn new(projects: Vec<RecentProject>) -> Self {
        let fake = Self::default();
        fake.write(&projects).unwrap();
        fake
    }
}

impl RecentBackend for FakeRecent {
    fn read(&self) -> Result<Vec<RecentProject>> {
        Ok(self.projects.lock().unwrap().clone())
    }

    fn write(&self, projects: &[RecentProject]) -> Result<()> {
        let mut sorted = projects.to_vec();
        sorted.sort_by_key(|project| std::cmp::Reverse(project.opened));
        *self.projects.lock().unwrap() = sorted;
        Ok(())
    }

    fn read_tabs(&self) -> Result<Vec<WorktreeTabs>> {
        Ok(self.tabs.lock().unwrap().clone())
    }

    fn write_tabs(&self, tabs: &[WorktreeTabs]) -> Result<()> {
        *self.tabs.lock().unwrap() = tabs.to_vec();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
