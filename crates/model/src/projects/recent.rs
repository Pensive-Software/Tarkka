//! How `Projects` remembers the worktrees shown, and opens those projects again at launch.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;
use futures::channel::oneshot;
use gpui::{Context, Task};

use super::{ProjectId, Projects};
use crate::{Backend, Origin, RecentBackend, RecentProject, queue::Queue};

/// How many projects are remembered.
const KEPT: usize = 20;

/// The projects remembered, most recent first, and where they're kept.
pub(super) struct Recent {
    backend: Backend<dyn RecentBackend>,
    projects: Vec<RecentProject>,
    /// Saves of the list, one at a time, so an older list never lands last.
    writes: Queue,
}

impl Recent {
    /// Puts `project` first, in place of the one at its root, and saves the list.
    fn remember(&mut self, project: RecentProject, cx: &mut Context<Projects>) {
        self.projects.retain(|known| known.root != project.root);
        self.projects.insert(0, project);
        self.projects.truncate(KEPT);
        self.save(cx);
    }

    fn forget(&mut self, root: &Path, cx: &mut Context<Projects>) {
        self.projects.retain(|known| known.root != root);
        self.save(cx);
    }

    /// Adds the projects read at launch after those remembered since.
    fn restore(&mut self, read: Vec<RecentProject>) {
        for project in read {
            if self.projects.iter().all(|known| known.root != project.root) {
                self.projects.push(project);
            }
        }
        self.projects.truncate(KEPT);
    }

    fn save(&mut self, cx: &mut Context<Projects>) {
        let (backend, projects) = (self.backend.clone(), self.projects.clone());
        self.writes.push(
            async move |_, cx| {
                let write = cx.update(|cx| {
                    backend.call(
                        "Couldn't remember the projects opened",
                        move |backend| backend.write(&projects),
                        cx,
                    )
                });
                // The backend reports a failure.
                write.await.ok();
            },
            cx,
        );
    }
}

/// What launch opens: a path from the command line, or a project remembered.
pub(super) enum Reopen {
    Path(PathBuf),
    Remembered(RecentProject),
}

impl Projects {
    /// Remembers each worktree shown from now on through `backend`, when there is one, and opens
    /// each of `paths` and then each project remembered, one at a time. Resolves to the worktree
    /// the first window shows as soon as one opens: the first path's, or else the one last shown.
    /// `None` when nothing opens. Without a Git to use they all wait until there is one.
    pub fn launch(
        &mut self,
        backend: Option<Arc<dyn RecentBackend>>,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<Option<(ProjectId, PathBuf)>> {
        let read = backend.map(|backend| {
            let backend = Backend::new(backend, Origin::Config);
            let tabs = self.read_tabs(backend.clone(), cx);
            let read = backend.call(
                "Couldn't read the projects opened before",
                |backend| backend.read(),
                cx,
            );
            self.recent = Some(Recent {
                backend,
                projects: Vec::new(),
                writes: Queue::default(),
            });
            (read, tabs)
        });
        let looking = self.check_git(cx);
        let (shown, first) = oneshot::channel();
        cx.spawn(async move |this, cx| {
            let remembered = match read {
                Some((read, tabs)) => {
                    tabs.await;
                    read.await.unwrap_or_default()
                }
                None => Vec::new(),
            };
            looking.await;
            let reopens = this.update(cx, |this, _| {
                if let Some(recent) = &mut this.recent {
                    recent.restore(remembered.clone());
                }
                let paths = paths.into_iter().map(Reopen::Path);
                let remembered = remembered.into_iter().map(Reopen::Remembered);
                this.wait_for_git(paths.chain(remembered).collect())
            });
            let Ok(reopens) = reopens else {
                return;
            };
            let mut shown = Some(shown);
            for reopen in reopens {
                let Ok(opening) = this.update(cx, |this, cx| this.reopen(reopen, cx)) else {
                    return;
                };
                if let Ok(opened) = opening.await
                    && let Some(shown) = shown.take()
                {
                    shown.send(Some(opened)).ok();
                }
            }
            if let Some(shown) = shown {
                shown.send(None).ok();
            }
        })
        .detach();
        cx.background_executor()
            .spawn(async move { first.await.ok().flatten() })
    }

    /// Notes that a window now shows `project`'s `worktree`, so it's the most recently opened and
    /// the next launch shows it.
    pub fn shown(&mut self, project: ProjectId, worktree: PathBuf, cx: &mut Context<Self>) {
        let now = self.now();
        let Some(known) = self.projects.iter_mut().find(|known| known.id == project) else {
            return;
        };
        known.last_opened = now;
        let root = known.repository.root.clone();
        self.remember(
            RecentProject {
                root,
                worktree,
                opened: now,
            },
            cx,
        );
        cx.notify();
    }

    /// The worktree of `project` that a window showed last, or its main one.
    pub fn last_shown(&self, project: ProjectId) -> Option<&Path> {
        let repository = &self.project(project)?.repository;
        let mut recent = self.recent.iter().flat_map(|recent| &recent.projects);
        let last = recent.find(|known| known.root == repository.root);
        let mut worktrees = repository.worktrees.iter().map(|it| it.path.as_path());
        let there = last.and_then(|last| worktrees.find(|path| *path == last.worktree));
        Some(there.unwrap_or(&repository.root))
    }

    pub(super) fn remember(&mut self, project: RecentProject, cx: &mut Context<Self>) {
        if let Some(recent) = &mut self.recent {
            recent.remember(project, cx);
        }
    }

    /// Opens `reopen`, resolving to its project and the worktree to show.
    pub(super) fn reopen(
        &mut self,
        reopen: Reopen,
        cx: &mut Context<Self>,
    ) -> Task<Result<(ProjectId, PathBuf)>> {
        match reopen {
            Reopen::Path(path) => self.open(path, cx),
            Reopen::Remembered(remembered) => self.reopen_remembered(remembered, cx),
        }
    }

    /// Reads the repository at `remembered`'s root and adds it as opened when it last was. Its
    /// worktree shows, or the root when that worktree is gone. One that won't read is forgotten.
    fn reopen_remembered(
        &mut self,
        remembered: RecentProject,
        cx: &mut Context<Self>,
    ) -> Task<Result<(ProjectId, PathBuf)>> {
        let RecentProject {
            root,
            worktree,
            opened,
        } = remembered;
        if let Some(known) = self
            .projects
            .iter()
            .find(|known| known.repository.root == root)
        {
            // Git gave the root as it was remembered, so it gives the worktree that way too.
            let worktree = (known.repository).worktree_containing(&worktree, Path::to_path_buf);
            return Task::ready(Ok((known.id, worktree.to_path_buf())));
        }
        let title = format!("Couldn't open {}", root.display());
        let read = self.call_git(
            &root,
            title,
            move |git, root, trust| {
                let repository = git.repository(root, trust)?;
                let worktree = git.worktree_at(&repository, &worktree);
                Ok((repository, worktree))
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let (repository, worktree) = match read.await {
                Ok(read) => read,
                Err(error) => {
                    this.update(cx, |this, cx| {
                        if let Some(recent) = &mut this.recent {
                            recent.forget(&root, cx);
                        }
                    })?;
                    return Err(error);
                }
            };
            this.update(cx, |this, cx| {
                let project = this.add(repository, opened);
                cx.notify();
                (project, worktree)
            })
        })
    }
}

#[cfg(test)]
mod tests;
