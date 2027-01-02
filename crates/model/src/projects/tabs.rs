//! How `Projects` remembers the tabs open in each worktree, for when it shows again.

use std::path::Path;

use gpui::{App, Context, Task};

use super::Projects;
use crate::{Backend, Failure, OpenTabs, RecentBackend, Unpicked, WorktreeTabs, queue::Queue};

/// How many worktrees' tabs are remembered.
const KEPT: usize = 100;

#[derive(Default)]
pub(super) struct RememberedTabs {
    /// The one whose tabs changed last comes first.
    worktrees: Vec<WorktreeTabs>,
    /// `None` until launch gives one, so they last only as long as Tarkka runs.
    backend: Option<Backend<dyn RecentBackend>>,
    writes: Queue,
    /// Whether a write is yet to start, which takes in every change until it does.
    write_waits: bool,
}

impl Projects {
    /// The tabs last open in `worktree`, if any were remembered there.
    pub fn remembered_tabs(&self, worktree: &Path) -> Option<&OpenTabs> {
        let mut known = self.tabs.worktrees.iter();
        Some(&known.find(|it| it.worktree == worktree)?.tabs)
    }

    /// Whether `worktree` has no tabs to reopen, and not because the user closed them all.
    pub fn opens_afresh(&self, worktree: &Path) -> bool {
        self.remembered_tabs(worktree)
            .is_none_or(|tabs| tabs.first.tabs.is_empty() && tabs.unpicked != Unpicked::ClosedAll)
    }

    /// Remembers `tabs` as those open in `worktree`, in place of any before.
    pub fn remember_tabs(&mut self, worktree: &Path, tabs: OpenTabs, cx: &mut Context<Self>) {
        let known = &mut self.tabs.worktrees;
        known.retain(|it| it.worktree != worktree);
        let worktree = worktree.to_path_buf();
        known.insert(0, WorktreeTabs { worktree, tabs });
        known.truncate(KEPT);
        self.save_tabs(cx);
    }

    pub(super) fn forget_tabs(&mut self, worktree: &Path, cx: &mut Context<Self>) {
        let known = &mut self.tabs.worktrees;
        known.retain(|it| it.worktree != worktree);
        self.save_tabs(cx);
    }

    /// Adds the tabs `backend` has to those remembered since, and keeps them there from now on.
    pub(super) fn read_tabs(
        &mut self,
        backend: Backend<dyn RecentBackend>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let read = backend.call(
            Failure::quiet("Couldn't read the tabs open before"),
            |backend| backend.read_tabs(),
            cx,
        );
        self.tabs.backend = Some(backend);
        cx.spawn(async move |this, cx| {
            let read = read.await.unwrap_or_default();
            this.update(cx, |this, _| {
                for tabs in read {
                    if this.remembered_tabs(&tabs.worktree).is_none() {
                        this.tabs.worktrees.push(tabs);
                    }
                }
            })
            .ok();
        })
    }

    /// Writes the tabs as the app quits, unless they're written already. Only work off the UI thread
    /// still runs by then, so a write that waits never starts.
    pub fn save_tabs_at_quit(&self, cx: &App) -> Task<()> {
        let Some(backend) = (self.tabs.backend.as_ref()).filter(|_| self.tabs.writes.is_busy())
        else {
            return Task::ready(());
        };
        let tabs = self.tabs.worktrees.clone();
        backend.last_call(move |backend| backend.write_tabs(&tabs), cx)
    }

    fn save_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(backend) = self.tabs.backend.clone() else {
            return;
        };
        if std::mem::replace(&mut self.tabs.write_waits, true) {
            return;
        }
        self.tabs.writes.push(
            async move |this, cx| {
                let write = this.update(cx, |this: &mut Self, cx| {
                    this.tabs.write_waits = false;
                    let tabs = this.tabs.worktrees.clone();
                    backend.call(
                        Failure::quiet("Couldn't remember the tabs open"),
                        move |backend| backend.write_tabs(&tabs),
                        cx,
                    )
                });
                if let Ok(write) = write {
                    // The backend reports a failure.
                    write.await.ok();
                }
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests;
