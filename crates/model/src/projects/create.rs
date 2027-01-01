//! Repositories Tarkka makes, a clone or a new one, opened once Git has made them.

use std::path::PathBuf;

use anyhow::{Result, anyhow};
use gpui::{Context, Task};

use super::{Operation, ProjectId, Projects, operations::Says};

impl Projects {
    /// Clones `url` into `path` and opens it. Nothing cloned is trusted, so Git only reads it
    /// until the user says otherwise. One clone runs at a time. A failure is returned for the
    /// title bar to show, and held without a toast.
    pub fn clone_repository(
        &mut self,
        url: String,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<Result<ProjectId>> {
        let operation = Operation::Clone {
            url: url.clone(),
            path: path.clone(),
        };
        let start = |this: &mut Self, failure, cx: &mut Context<Self>| {
            if this.trusted_repositories().is_none() {
                return Task::ready(Err(trust_unknown()));
            }
            let target = path.clone();
            let made = this
                .git
                .call(failure, move |git| git.clone_repository(&url, &target), cx);
            this.open_made(made, path, false, cx)
        };
        self.run(operation, None, start, |_| Says::Done, cx)
    }

    /// Makes an empty repository at `path` and opens it, trusted, since the user just made it. A
    /// failure is returned and held as [`Self::clone_repository`]'s is.
    pub fn create(&mut self, path: PathBuf, cx: &mut Context<Self>) -> Task<Result<ProjectId>> {
        let operation = Operation::Create { path: path.clone() };
        let start = |this: &mut Self, failure, cx: &mut Context<Self>| {
            if this.trusted_repositories().is_none() {
                return Task::ready(Err(trust_unknown()));
            }
            let target = path.clone();
            let made = this.git.call(failure, move |git| git.init(&target), cx);
            this.open_made(made, path, true, cx)
        };
        self.run(operation, None, start, |_| Says::Done, cx)
    }

    /// Opens the repository at `path` once `made` has made it, and trusts it if `trusted`, or
    /// else stops trusting a repository that was once at the same path.
    fn open_made(
        &mut self,
        made: Task<Result<()>>,
        path: PathBuf,
        trusted: bool,
        cx: &mut Context<Self>,
    ) -> Task<Result<ProjectId>> {
        cx.spawn(async move |this, cx| {
            made.await?;
            let (project, _) = this.update(cx, |this, cx| this.open(path, cx))?.await?;
            this.update(cx, |this, cx| this.set_trust(project, trusted, cx))?
                .await?;
            Ok(project)
        })
    }
}

/// Why nothing is made before the trusted list is read: trusting what's made, or not, would
/// replace the list.
fn trust_unknown() -> anyhow::Error {
    anyhow!("Tarkka hasn't read which repositories are trusted yet")
}

#[cfg(test)]
mod tests;
