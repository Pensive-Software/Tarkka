//! A `GitBackend` that runs the `git` command line.

mod apart;
mod blame;
mod changes;
mod checkout;
mod command;
mod commit;
mod conflicts;
mod create;
mod files;
mod find;
mod merge;
mod parse;
mod pull_request;
mod rebase;
mod remote;
mod removal;
mod repo_config;
mod revert;
mod settling;
#[cfg(unix)]
mod shell_path;
mod staging;
mod stash;
mod versions;

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};

use anyhow::{Context as _, Result};
use model::{
    Blame, Blamed, Branch, ChangedFile, Changes, CheckedOut, Checkout, Commit, CommitChanges,
    Comparison, ConflictSide, ConflictSides, Earlier, FileVersions, FolderContents, GitBackend,
    GitProblem, Head, Identity, Loss, Merged, Popped, Prompts, PullRequestCommits, Reconcile,
    RemoteBranch, Repository, Restore, Restored, Reverted, Source, TomlFile, Trust, Unmerged,
    Version, Worktree, WorktreeFiles,
};

/// The key in a repository's Git config that holds its project id.
const PROJECT_ID: &str = "tarkka.project";
/// The key in a repository's Git config that holds the key Tarkka trusts it by.
const TRUST_KEY: &str = "tarkka.trust";

/// Each part Git can't give is left out: a missing id, no commits yet, or no remotes.
fn identity(git: &Runner<'_>) -> Identity {
    let text = |args: &[&str]| {
        git.git(args)
            .ok()
            .map(|output| String::from_utf8_lossy(&output).into_owned())
    };
    let shallow = text(&["rev-parse", "--is-shallow-repository"])
        .is_some_and(|shallow| shallow.trim() == "true");
    let first_commits = match shallow {
        true => Vec::new(),
        false => text(&["rev-list", "--max-parents=0", "HEAD"])
            .map(|commits| commits.lines().map(String::from).collect())
            .unwrap_or_default(),
    };
    let remotes = text(&["config", "--get-regexp", r"^remote\..*\.url$"])
        .map(|remotes| {
            remotes
                .lines()
                .filter_map(|line| line.split_once(' '))
                .map(|(_, url)| model::remote_key(url))
                .collect()
        })
        .unwrap_or_default();
    Identity {
        id: local_config(git, PROJECT_ID),
        first_commits,
        remotes,
    }
}

fn local_config(git: &Runner<'_>, key: &str) -> Option<String> {
    let value = git.git(&["config", "--local", "--get", key]).ok()?;
    let value = String::from_utf8_lossy(&value).trim().to_string();
    (!value.is_empty()).then_some(value)
}

/// 128 bits from the system's random source, as hex.
fn random_hex() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("no random bytes: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

use crate::{command::Runner, find::Finder, parse::ListedWorktree};

type ShellPath = LazyLock<Option<OsString>, Box<dyn FnOnce() -> Option<OsString> + Send>>;

/// Runs the `git` command line, with the Git it finds on first use.
#[derive(Debug)]
pub struct GitCli {
    finder: Finder,
    /// The `PATH` of the user's shell, read when it's first needed.
    shell_path: ShellPath,
}

impl GitBackend for GitCli {
    fn problem(&self) -> Option<GitProblem> {
        self.finder.look_again().err()
    }

    fn repository(&self, path: &Path, trust: Trust) -> Result<Repository> {
        let listed = parse::worktrees(&self.at(path, trust)?.git(parse::WORKTREES)?);
        let root = listed
            .first()
            .map(|worktree| worktree.path.clone())
            .context("Git listed no worktrees")?;
        let listed = listed
            .into_iter()
            // Git keeps listing a locked worktree after its folder is deleted.
            .filter(|worktree| worktree.checked_out && worktree.path.is_dir())
            .collect();
        let git = self.at(&root, trust)?;
        let trust_key = local_config(&git, TRUST_KEY);
        Ok(Repository {
            worktrees: worktrees(&git, listed, trust_key.as_deref())?,
            branches: branches(&git)?,
            remote_branches: remote_branches(&git)?,
            identity: identity(&git),
            trust_key,
            root,
        })
    }

    fn worktree_at(&self, repository: &Repository, path: &Path) -> PathBuf {
        // Windows resolves a path to its `\\?\` form, which Git never lists, so both sides are
        // resolved and only compared.
        let resolve = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        repository.worktree_containing(path, resolve).to_path_buf()
    }

    fn set_project_id(&self, path: &Path, trust: Trust, id: &str) -> Result<()> {
        self.at(path, trust)?
            .git(&["config", "--local", PROJECT_ID, id])?;
        Ok(())
    }

    fn make_trust_key(&self, path: &Path, trust: Trust) -> Result<String> {
        let git = self.at(path, trust)?;
        if let Some(key) = local_config(&git, TRUST_KEY) {
            return Ok(key);
        }
        let key = random_hex()?;
        git.git(&["config", "--local", TRUST_KEY, &key])?;
        Ok(key)
    }

    fn trust_key(&self, path: &Path) -> Option<String> {
        // Reading one setting runs nothing the config names, so there's nothing to restrict.
        local_config(&self.at(path, Trust::Trusted).ok()?, TRUST_KEY)
    }

    fn changes(
        &self,
        worktree: &Path,
        trust: Trust,
        earlier: Earlier,
        base: Option<&str>,
    ) -> Result<Changes> {
        changes::changes(&self.at(worktree, trust)?, earlier, base)
    }

    fn history(&self, worktree: &Path, trust: Trust) -> Result<Vec<Commit>> {
        changes::history(&self.at(worktree, trust)?)
    }

    fn versions(
        &self,
        worktree: &Path,
        trust: Trust,
        source: &Source,
        files: &[ChangedFile],
    ) -> Result<Vec<Result<FileVersions>>> {
        versions::versions(&self.at(worktree, trust)?, source, files)
    }

    fn commit_changes(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<CommitChanges> {
        changes::commit_changes(&self.at(worktree, trust)?, sha)
    }

    fn changed_paths(
        &self,
        worktree: &Path,
        trust: Trust,
        commits: &[&str],
    ) -> Result<HashSet<PathBuf>> {
        changes::changed_paths(&self.at(worktree, trust)?, commits)
    }

    fn blame(&self, worktree: &Path, trust: Trust, file: &Blamed) -> Result<Blame> {
        blame::blame(&self.at(worktree, trust)?, file)
    }

    fn pull_request_changes(
        &self,
        worktree: &Path,
        trust: Trust,
        commits: &PullRequestCommits,
    ) -> Result<Comparison> {
        let git = self.at(worktree, trust)?;
        if !pull_request::has_commits(&git, commits)? {
            pull_request::fetch(&self.writing(worktree, trust)?, commits)?;
        }
        pull_request::compare(&git, commits)
    }

    fn check_out_apart(
        &self,
        worktree: &Path,
        trust: Trust,
        sha: &str,
        folder: &Path,
    ) -> Result<CheckedOut> {
        apart::check_out(self.writing(worktree, trust)?, sha, folder)
    }

    fn conflict_sides(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<ConflictSides> {
        conflicts::sides(&self.at(worktree, trust)?, path)
    }

    fn reopen_conflict(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()> {
        conflicts::reopen(&self.writing(worktree, trust)?, path)
    }

    fn restart_conflict(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()> {
        conflicts::restart(&self.writing(worktree, trust)?, path)
    }

    fn take_side(
        &self,
        worktree: &Path,
        trust: Trust,
        path: &Path,
        side: ConflictSide,
    ) -> Result<()> {
        conflicts::take(&self.writing(worktree, trust)?, path, side)
    }

    fn files(&self, worktree: &Path, trust: Trust) -> Result<WorktreeFiles> {
        files::files(&self.at(worktree, trust)?)
    }

    fn read_folder(&self, worktree: &Path, path: &Path) -> Result<FolderContents> {
        disk::read_folder(worktree, path)
    }

    fn read_file(&self, worktree: &Path, path: &Path) -> Result<Version> {
        versions::read_file(worktree, path)
    }

    fn linked_file(&self, worktree: &Path, path: &Path) -> Result<PathBuf> {
        disk::linked_file(worktree, path)
    }

    fn read_linked(&self, worktree: &Path, path: &Path, most: u64) -> Result<Vec<u8>> {
        disk::read_linked(worktree, path, most)
    }

    fn write_file(&self, worktree: &Path, path: &Path, contents: &[u8]) -> Result<()> {
        disk::replace_file(&worktree.join(path), contents)
    }

    fn create_file(&self, worktree: &Path, path: &Path) -> Result<()> {
        disk::create_file(worktree, path)
    }

    fn toml_files(&self, worktree: &Path, folder: &Path) -> Result<Vec<TomlFile>> {
        disk::toml_files(&worktree.join(folder))
    }

    fn set_staged(
        &self,
        worktree: &Path,
        trust: Trust,
        paths: &[PathBuf],
        staged: bool,
    ) -> Result<()> {
        staging::set_staged(&self.writing(worktree, trust)?, paths, staged)
    }

    fn delete_file(&self, worktree: &Path, trust: Trust, path: &Path) -> Result<()> {
        staging::delete(&self.writing(worktree, trust)?, path)
    }

    fn commit(&self, worktree: &Path, trust: Trust, message: &str) -> Result<()> {
        commit::commit(&self.writing(worktree, trust)?, message)
    }

    fn amend(&self, worktree: &Path, trust: Trust, message: &str) -> Result<String> {
        commit::amend(&self.writing(worktree, trust)?, message)
    }

    fn undo_amend(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<()> {
        commit::undo_amend(&self.writing(worktree, trust)?, sha)
    }

    fn undo_commit(&self, worktree: &Path, trust: Trust) -> Result<()> {
        commit::undo(&self.writing(worktree, trust)?)
    }

    fn revert(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<Reverted> {
        revert::revert(&self.writing(worktree, trust)?, sha)
    }

    fn undo_revert(&self, worktree: &Path, trust: Trust, reverted: &Reverted) -> Result<()> {
        revert::undo(&self.writing(worktree, trust)?, reverted)
    }

    fn fetch(&self, worktree: &Path, trust: Trust, prompts: Prompts) -> Result<bool> {
        remote::fetch(&self.writing(worktree, trust)?.prompting(prompts))
    }

    fn pull(&self, worktree: &Path, trust: Trust) -> Result<bool> {
        remote::pull(&self.writing(worktree, trust)?)
    }

    fn pull_with(&self, worktree: &Path, trust: Trust, how: Reconcile) -> Result<Merged> {
        remote::pull_with(&self.writing(worktree, trust)?, how)
    }

    fn continue_rebase(&self, worktree: &Path, trust: Trust) -> Result<Merged> {
        rebase::go_on(&self.writing(worktree, trust)?)
    }

    fn abort_rebase(&self, worktree: &Path, trust: Trust) -> Result<()> {
        rebase::abort(&self.writing(worktree, trust)?)
    }

    fn push(&self, worktree: &Path, trust: Trust) -> Result<bool> {
        remote::push(&self.writing(worktree, trust)?)
    }

    fn check_out(&self, worktree: &Path, trust: Trust, checkout: &Checkout) -> Result<()> {
        checkout::check_out(&self.writing(worktree, trust)?, checkout)
    }

    fn clone_repository(&self, url: &str, path: &Path) -> Result<()> {
        create::clone(self, url, path)
    }

    fn init(&self, path: &Path) -> Result<()> {
        create::init(self, path)
    }

    fn add_worktree(
        &self,
        worktree: &Path,
        trust: Trust,
        folder: &Path,
        checkout: &Checkout,
    ) -> Result<PathBuf> {
        checkout::add_worktree(&self.writing(worktree, trust)?, folder, checkout)
    }

    fn remove_worktree(
        &self,
        worktree: &Path,
        trust: Trust,
        folder: &Path,
        loss: Loss,
    ) -> Result<()> {
        removal::remove_worktree(&self.writing(worktree, trust)?, folder, loss)
    }

    fn delete_branch(
        &self,
        worktree: &Path,
        trust: Trust,
        branch: &str,
        base: Option<&str>,
        loss: Loss,
    ) -> Result<()> {
        removal::delete_branch(&self.writing(worktree, trust)?, branch, base, loss)
    }

    fn unmerged(&self, path: &Path, trust: Trust, base: Option<&str>) -> Result<Unmerged> {
        removal::unmerged(&self.at(path, trust)?, base)
    }

    fn merge(&self, worktree: &Path, trust: Trust, branch: &str) -> Result<Merged> {
        merge::merge(&self.writing(worktree, trust)?, branch)
    }

    fn abort_merge(&self, worktree: &Path, trust: Trust) -> Result<()> {
        merge::abort(&self.writing(worktree, trust)?)
    }

    fn end_settling(&self, worktree: &Path, trust: Trust, popped: Option<&Popped>) -> Result<()> {
        settling::end(&self.writing(worktree, trust)?, popped)
    }

    fn stash(&self, worktree: &Path, trust: Trust, message: &str) -> Result<()> {
        stash::stash(&self.writing(worktree, trust)?, message)
    }

    fn restore_stash(
        &self,
        worktree: &Path,
        trust: Trust,
        sha: &str,
        restore: Restore,
    ) -> Result<Restored> {
        stash::restore(&self.writing(worktree, trust)?, sha, restore)
    }

    fn drop_stash(&self, worktree: &Path, trust: Trust, sha: &str) -> Result<()> {
        stash::drop_stash(&self.writing(worktree, trust)?, sha)
    }

    fn discard(
        &self,
        worktree: &Path,
        trust: Trust,
        paths: &[PathBuf],
        message: &str,
    ) -> Result<String> {
        stash::stash_paths(&self.writing(worktree, trust)?, paths, message)
    }
}

fn worktrees(
    git: &Runner<'_>,
    listed: Vec<ListedWorktree>,
    trust_key: Option<&str>,
) -> Result<Vec<Worktree>> {
    let heads: Vec<&str> = listed
        .iter()
        .filter_map(|worktree| worktree.head.as_deref())
        .collect();
    let commit_times: HashMap<String, SystemTime> = if heads.is_empty() {
        HashMap::new()
    } else {
        parse::named_times(&git.git(&parse::commit_times_args(&heads))?).collect()
    };
    Ok(listed
        .into_iter()
        .map(|worktree| {
            let detached = worktree.head.as_ref().filter(|_| worktree.branch.is_none());
            // Counted as none when Git can't say, as a worktree's uncommitted files are.
            let commits_only_here = detached
                .and_then(|head| removal::commits_only_at(git, head).ok())
                .unwrap_or(0);
            let here = git.at_worktree(&worktree.path, trust_key).ok();
            let head = head(here.as_ref(), &worktree);
            let committed = worktree
                .head
                .and_then(|head| commit_times.get(&head).copied());
            // A worktree whose status Git can't read still shows, dated by its commit.
            let (uncommitted, changed) = here
                .and_then(|here| uncommitted(&here).ok())
                .unwrap_or_default();
            Worktree {
                path: worktree.path,
                head,
                last_change: committed.max(changed).unwrap_or(SystemTime::UNIX_EPOCH),
                uncommitted,
                commits_only_here,
            }
        })
        .collect())
}

/// Git lists a worktree partway through a rebase as detached. `here` runs in the worktree.
fn head(here: Option<&Runner<'_>>, worktree: &ListedWorktree) -> Head {
    if let Some(branch) = &worktree.branch {
        return Head::Branch(branch.clone().into());
    }
    match here.and_then(rebase::branch) {
        Some(branch) => Head::Rebasing(branch.into()),
        None => Head::Detached(worktree.head.clone().unwrap_or_default().into()),
    }
}

fn branches(git: &Runner<'_>) -> Result<Vec<Branch>> {
    Ok(parse::branches(&git.git(parse::BRANCHES)?).collect())
}

/// The branches fetched from the remotes Git lists. A remote's name can have a `/` in it, so each
/// ref's remote is the longest that starts it. A remote's `HEAD` only points at one of its
/// branches, and a ref no remote starts is left from one that was removed.
fn remote_branches(git: &Runner<'_>) -> Result<Vec<RemoteBranch>> {
    let remotes = git.git(&["remote"])?;
    let remotes = String::from_utf8_lossy(&remotes);
    Ok(parse::named_times(&git.git(parse::REMOTE_BRANCHES)?)
        .filter_map(|(full_name, last_commit)| {
            let split = remotes.lines().filter_map(|remote| {
                let name = full_name.strip_prefix(remote)?.strip_prefix('/')?;
                Some((remote, name))
            });
            let (remote, name) = split.min_by_key(|(_, name)| name.len())?;
            (name != "HEAD").then(|| RemoteBranch::new(remote, name, last_commit))
        })
        .collect())
}

/// How many files have uncommitted changes in the worktree `git` runs in, counted as its changes
/// list them, and when the newest was saved, if it has any.
fn uncommitted(git: &Runner<'_>) -> Result<(usize, Option<SystemTime>)> {
    let status = git.git(&[parse::UNCOMMITTED, git.submodule_args()].concat())?;
    let files = parse::uncommitted(&status);
    let saved = files
        .iter()
        // A deleted file has no time to report.
        .filter_map(|file| {
            fs::metadata(git.dir().join(&file.path))
                .ok()?
                .modified()
                .ok()
        });
    Ok((files.len(), saved.max()))
}

#[cfg(test)]
mod tests;
