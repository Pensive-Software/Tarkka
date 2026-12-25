//! Goes on with or aborts a rebase left to finish, and reads how far one got.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::Result;
use model::{Merged, Rebasing, Replayed, short_sha};

use crate::{command::Runner, conflicts, merge::message, parse};

/// Commits the commit that stopped as it's now resolved, with its own message, and goes on.
/// Stopping again, on the next commit that conflicts, isn't a failure. Git refuses while the
/// commit that stopped still has a conflict.
pub(crate) fn go_on(cli: &Runner<'_>) -> Result<Merged> {
    let conflicted = conflicts::any(cli)?;
    match cli.git(&["rebase", "--continue"]) {
        Ok(_) => Ok(Merged::Done),
        Err(_) if rebasing(cli).is_some() && conflicts::stopped_on(cli, conflicted)? => {
            Ok(Merged::Conflicted)
        }
        Err(error) => Err(error),
    }
}

pub(crate) fn abort(cli: &Runner<'_>) -> Result<()> {
    cli.git(&["rebase", "--abort"]).map(drop)
}

/// The branch that the rebase left to finish in the worktree moves once it ends. `None` with no
/// rebase, and for one that began on a detached head.
pub(crate) fn branch(cli: &Runner<'_>) -> Option<String> {
    let name = read(&folder(cli)?, "head-name")?;
    name.strip_prefix("refs/heads/").map(str::to_owned)
}

/// The rebase left to finish in the worktree, if any.
pub(crate) fn rebasing(cli: &Runner<'_>) -> Option<Rebasing> {
    let folder = folder(cli)?;
    let onto = read(&folder, "onto")?;
    let read = |name| read(&folder, name).unwrap_or_default();
    let (done, left) = (read("done"), read("git-rebase-todo"));
    let commits: Vec<&str> = [&done, &left]
        .into_iter()
        .flat_map(|it| replayed(it))
        .collect();
    Some(Rebasing {
        onto: named(cli, &onto).into(),
        commits: titled(cli, &commits),
        step: replayed(&done).count(),
        message: message(&read("message")).into(),
        conflicted: conflicts::files(cli).unwrap_or_default(),
    })
}

/// The commits that the lines of a rebase's `list` make again. Its other lines run a command, drop
/// a commit or move HEAD.
fn replayed(list: &str) -> impl Iterator<Item = &str> {
    list.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        let command = words.next()?;
        let picks = ["pick", "reword", "edit", "squash", "fixup"];
        let mut commit = words.next()?;
        // `fixup -C` takes the commit's message too, and only `merge -C` takes a merge there was.
        let flagged = commit.starts_with('-');
        if flagged {
            commit = words.next()?;
        }
        (picks.contains(&command) || command == "merge" && flagged).then_some(commit)
    })
}

fn titled(cli: &Runner<'_>, commits: &[&str]) -> Vec<Replayed> {
    if commits.is_empty() {
        return Vec::new();
    }
    let titles = cli.git(&[parse::COMMIT_TITLES, commits].concat());
    let titles = parse::commit_titles(&titles.unwrap_or_default());
    let titled = commits.iter().map(|sha| Replayed {
        sha: short_sha(sha).into(),
        title: titles.get(*sha).cloned().unwrap_or_default().into(),
    });
    titled.collect()
}

/// Where Git keeps the state of a rebase in the worktree, whether or not one is left to finish.
fn folder(cli: &Runner<'_>) -> Option<PathBuf> {
    let folder = cli.git(&["rev-parse", "--git-path", "rebase-merge"]).ok()?;
    Some(cli.dir().join(text(&folder)))
}

fn read(folder: &Path, name: &str) -> Option<String> {
    let read = fs::read_to_string(folder.join(name)).ok()?;
    Some(read.trim().to_owned())
}

/// What the commit `sha` goes by: a remote branch there, or else a local one, or else its short
/// SHA.
fn named(cli: &Runner<'_>, sha: &str) -> String {
    let at = |refs: &str| {
        // A remote's HEAD points at one of its branches, which is the name to show.
        let format = "--format=%(symref)\t%(refname:short)";
        let listed = cli
            .git(&["for-each-ref", "--points-at", sha, format, refs])
            .ok()?;
        // Not trimmed: a branch's line starts with the tab that tells it from a HEAD.
        let listed = String::from_utf8_lossy(&listed);
        let mut branches = listed.lines().filter_map(|line| line.strip_prefix('\t'));
        branches.next().map(str::to_owned)
    };
    at("refs/remotes")
        .or_else(|| at("refs/heads"))
        .unwrap_or_else(|| short_sha(sha).to_owned())
}

fn text(output: &[u8]) -> String {
    String::from_utf8_lossy(output).trim().to_owned()
}
