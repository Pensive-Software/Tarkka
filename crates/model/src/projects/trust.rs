//! Which repositories Tarkka may run code from, as `trusted.toml` in the config folder lists
//! them. Language servers start only in a trusted repository, since one like rust-analyzer runs
//! the repository's build scripts and macros.
//!
//! A repository is trusted by the path of its root, and by a key Tarkka keeps in its own Git
//! config when the user trusts it. Project settings follow a repository by its id, first commit or
//! remote, but a fork or a copied folder can match those, so trust never does. A clone never
//! copies Git config, so another repository put where a trusted one was has no key and is asked
//! about again.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use gpui::{App, Context, Task};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::{ProjectId, Projects, ProjectsEvent};
use crate::{Failure, GitBackend, Repository};

/// What Tarkka may run from a repository, and whether it may change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    /// The user trusts it, so its language servers start and Git runs as it's set up to.
    Trusted,
    /// Tarkka only reads it, and Git runs nothing its config names.
    Restricted,
}

impl Trust {
    /// Fails for a restricted repository, which Tarkka doesn't change.
    pub fn allow_write(self) -> Result<()> {
        match self {
            Self::Trusted => Ok(()),
            Self::Restricted => bail!("the repository isn't trusted, so Tarkka only reads it"),
        }
    }
}

/// The roots of the repositories the user trusts, each with a hash of the trust key its repository
/// keeps. The file holds the hash, so whoever reads it can't put the key in another repository. A
/// root listed before keys has none, and trusts nothing until the user trusts it again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustedRepositories {
    roots: BTreeMap<PathBuf, Option<String>>,
}

/// An older Tarkka reads `repositories` alone and trusts by path, as it did before keys.
#[derive(Deserialize)]
struct TrustedFile {
    #[serde(default)]
    repositories: Vec<PathBuf>,
    #[serde(default)]
    keys: BTreeMap<PathBuf, String>,
}

impl TrustedRepositories {
    /// Trusts each root with the trust key its repository keeps.
    pub fn new(roots: impl IntoIterator<Item = (impl Into<PathBuf>, impl AsRef<str>)>) -> Self {
        Self {
            roots: roots
                .into_iter()
                .map(|(root, key)| (root.into(), Some(hash(key.as_ref()))))
                .collect(),
        }
    }

    /// The text of `trusted.toml`. Empty text trusts nothing.
    pub fn parse(text: &str) -> Result<Self> {
        let TrustedFile {
            repositories,
            mut keys,
        } = toml::from_str(text)?;
        let roots = repositories
            .into_iter()
            .map(|root| {
                let hash = keys.remove(&root);
                (root, hash)
            })
            .collect();
        Ok(Self { roots })
    }

    /// The text `parse` reads back.
    pub fn to_text(&self) -> String {
        let quoted = |text: &str| toml::Value::String(text.to_string()).to_string();
        let mut text = String::from(
            "# The repositories Tarkka may run code from, by the path of each one's root.\n\
             repositories = [\n",
        );
        for root in self.roots.keys() {
            text.push_str(&format!("    {},\n", quoted(&root.to_string_lossy())));
        }
        text.push_str("]\n");
        let hashes: Vec<_> = self
            .roots
            .iter()
            .filter_map(|(root, hash)| Some((root, hash.as_ref()?)))
            .collect();
        if !hashes.is_empty() {
            text.push_str(
                "\n# A hash of the key each one keeps in its Git config. A repository without the \
                 key is asked about again.\n[keys]\n",
            );
            for (root, hash) in hashes {
                text.push_str(&format!(
                    "{} = {}\n",
                    quoted(&root.to_string_lossy()),
                    quoted(hash)
                ));
            }
        }
        text
    }

    /// Whether `repository` is at a trusted root and keeps that root's key.
    pub fn contains(&self, repository: &Repository) -> bool {
        let Some(Some(trusted)) = self.roots.get(&repository.root) else {
            return false;
        };
        let key = repository.trust_key.as_deref();
        key.is_some_and(|key| hash(key) == *trusted)
    }
}

/// SHA-256 of `key`, in hex.
fn hash(key: &str) -> String {
    Sha256::digest(key)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl Projects {
    /// Whether `project` is trusted, or `None` until the list of trusted repositories is known.
    pub fn trusts(&self, project: ProjectId) -> Option<bool> {
        let trusted = self.trusted.as_ref()?;
        let project = self.project(project)?;
        Some(trusted.contains(&project.repository))
    }

    /// Whether `project` is known not to be trusted, which it isn't until the list is read.
    pub fn untrusted(&self, project: ProjectId) -> bool {
        self.trusts(project) == Some(false)
    }

    pub fn trusted_repositories(&self) -> Option<&TrustedRepositories> {
        self.trusted.as_ref()
    }

    /// Takes `trusted` as the list, as read from `trusted.toml`.
    pub fn set_trusted_repositories(
        &mut self,
        trusted: TrustedRepositories,
        cx: &mut Context<Self>,
    ) {
        if self.trusted.as_ref() == Some(&trusted) {
            return;
        }
        self.change_trust(|this| this.insert_trusted(trusted), cx);
        cx.notify();
    }

    /// Trusts `project`'s repository, or stops trusting it, and says so for the list to be saved.
    /// Trusting it first keeps a trust key in its Git config, and fails if that can't be kept.
    pub fn set_trust(
        &mut self,
        project: ProjectId,
        trusted: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(root) = self
            .project(project)
            .map(|project| project.repository.root.clone())
        else {
            return Task::ready(Ok(()));
        };
        if !trusted {
            let mut list = self.trusted.clone().unwrap_or_default();
            if list.roots.remove(&root).is_some() {
                self.set_trusted_repositories(list, cx);
                cx.emit(ProjectsEvent::TrustChanged);
            }
            return Task::ready(Ok(()));
        }
        let key = self.call_git(
            &root,
            "Couldn't trust the repository",
            |git, root, trust| git.make_trust_key(root, trust),
            cx,
        );
        cx.spawn(async move |this, cx| {
            let key = key.await?;
            this.update(cx, |this, cx| {
                let mut list = this.trusted.clone().unwrap_or_default();
                list.roots.insert(root, Some(hash(&key)));
                let changed = this.trusted.as_ref() != Some(&list);
                this.change_trust(
                    |this| {
                        if let Some(project) = this.projects.iter_mut().find(|it| it.id == project)
                        {
                            project.repository.trust_key = Some(key);
                        }
                        this.insert_trusted(list);
                    },
                    cx,
                );
                if changed {
                    cx.emit(ProjectsEvent::TrustChanged);
                }
                cx.notify();
            })
        })
    }

    pub(crate) fn insert_trusted(&mut self, trusted: TrustedRepositories) {
        self.trusted = Some(trusted);
    }

    /// Runs `change` on what trust is decided from: the list, or a repository read again. Servers
    /// then start for the documents open in worktrees it trusts, and stop in those it no longer
    /// does. Git runs a repository's filters only once it's trusted, so what it read before in a
    /// worktree whose trust changed is read again.
    pub(super) fn change_trust<T>(
        &mut self,
        change: impl FnOnce(&mut Self) -> T,
        cx: &mut Context<Self>,
    ) -> T {
        let before: Vec<_> = self
            .worktrees
            .keys()
            .map(|worktree| (worktree.clone(), self.trust(worktree)))
            .collect();
        let result = change(self);
        let changed: Vec<_> = before
            .into_iter()
            .filter(|(worktree, trust)| self.trust(worktree) != *trust)
            .map(|(worktree, _)| worktree)
            .collect();
        if changed.is_empty() {
            return result;
        }
        self.stop_untrusted_language_servers(cx);
        self.attach_language_servers(cx);
        for worktree in changed {
            if self.changes(&worktree, cx).is_some() {
                self.read_changes(worktree.clone(), cx).detach();
            }
            self.refresh_documents(&worktree, |_| true, cx).detach();
        }
        result
    }

    /// How far the worktree at `worktree` is trusted: as far as the repository it belongs to, as
    /// last read.
    pub(super) fn trust(&self, worktree: &Path) -> Trust {
        match self.trusted_key(worktree) {
            Some(_) => Trust::Trusted,
            None => Trust::Restricted,
        }
    }

    /// The trust key of the repository the worktree at `worktree` belongs to, if it's trusted. A
    /// worktree of no known project isn't, since its key hasn't been read, and nothing is trusted
    /// before the list is known.
    fn trusted_key(&self, worktree: &Path) -> Option<&str> {
        let trusted = self.trusted.as_ref()?;
        let repository = self
            .projects
            .iter()
            .map(|project| &project.repository)
            .find(|repository| {
                repository.root == worktree
                    || repository.worktrees.iter().any(|it| it.path == worktree)
            })
            .filter(|repository| trusted.contains(repository))?;
        repository.trust_key.as_deref()
    }

    /// Runs `work` with Git off the UI thread, for the worktree at `worktree` as far as it's
    /// trusted. A failure is reported as `failure` says and returned.
    ///
    /// Another repository may have taken the trusted one's place since it was last read, so
    /// `work` is given [`Trust::Trusted`] only if the one there now keeps the same key.
    pub(super) fn call_git<T: Send + 'static>(
        &self,
        worktree: &Path,
        failure: impl Into<Failure>,
        work: impl FnOnce(&dyn GitBackend, &Path, Trust) -> Result<T> + Send + 'static,
        cx: &mut App,
    ) -> Task<Result<T>> {
        let key = self.trusted_key(worktree).map(str::to_owned);
        let worktree = worktree.to_path_buf();
        self.git.call(
            failure,
            move |git| {
                let trust = match key.is_some() && git.trust_key(&worktree) == key {
                    true => Trust::Trusted,
                    false => Trust::Restricted,
                };
                work(git, &worktree, trust)
            },
            cx,
        )
    }
}

#[cfg(test)]
mod tests;
