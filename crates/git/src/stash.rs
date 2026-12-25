//! Sets uncommitted work aside with `git stash`, lists what's set aside, and brings it back.

use std::{
    io,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use anyhow::{Result, bail};
use model::{Restore, Restored, Stash};

use crate::{command::Runner, conflicts, parse, settling, staging};

pub(crate) fn list(cli: &Runner<'_>) -> Result<Vec<Stash>> {
    let listed = cli.git(&["stash", "list", "--format=%H%x09%ct%x09%gs"])?;
    Ok(String::from_utf8_lossy(&listed)
        .lines()
        .filter_map(parse)
        .collect())
}

/// A line of [`list`]: the stash's commit, when it was made, and the subject Git gave it, which
/// is `On <branch>: <message>`, or `WIP on <branch>: <sha> <title>` without a message. Any other
/// subject, such as an autostash's, is the whole message.
fn parse(line: &str) -> Option<Stash> {
    let mut fields = line.splitn(3, '\t');
    let (sha, made, subject) = (fields.next()?, fields.next()?, fields.next()?);
    let (branch, message) = subject
        .strip_prefix("WIP on ")
        .or_else(|| subject.strip_prefix("On "))
        // Git allows no `:` in a branch name.
        .and_then(|on| on.split_once(": "))
        .map_or((None, subject), |(branch, message)| {
            ((branch != "(no branch)").then_some(branch), message)
        });
    Some(Stash {
        sha: sha.to_string().into(),
        branch: branch.map(|branch| branch.to_string().into()),
        message: message.to_string().into(),
        made: SystemTime::UNIX_EPOCH + Duration::from_secs(made.parse().ok()?),
    })
}

pub(crate) fn stash(cli: &Runner<'_>, message: &str) -> Result<()> {
    push(cli, &[], message).map(drop)
}

/// Stashes the changes to the files at `paths` and no others, untracked ones too, and returns
/// the stash's sha. The paths are taken literally, as staging takes them.
pub(crate) fn stash_paths(cli: &Runner<'_>, paths: &[PathBuf], message: &str) -> Result<String> {
    if paths.is_empty() {
        bail!("there are no changes to stash");
    }
    push(cli, paths, message)
}

/// Stashes the changes at `paths`, or every change when there are none. Git says nothing and
/// stashes nothing when there's nothing to stash, so this checks that a stash was made. Git
/// makes the stash before it leaves the files as committed, and fails there on a path whose
/// deletion is staged, so a stash made by a push that failed is dropped again.
fn push(cli: &Runner<'_>, paths: &[PathBuf], message: &str) -> Result<String> {
    let newest = || cli.git(&["rev-parse", "-q", "--verify", "refs/stash"]).ok();
    let before = newest();
    let push: &[&str] = &[
        "stash",
        "push",
        "--quiet",
        "--include-untracked",
        "--message",
        message,
    ];
    let pushed = if paths.is_empty() {
        cli.git(push)
    } else {
        // Without pathspecs, the flag makes Git leave the untracked files behind.
        staging::git_on(cli, push, paths)
    };
    let made = newest().filter(|made| Some(made) != before.as_ref());
    match (pushed, made) {
        (Ok(_), Some(made)) => Ok(String::from_utf8_lossy(&made).trim().to_owned()),
        (Ok(_), None) => bail!("there are no changes to stash"),
        (Err(error), made) => {
            if made.is_some() {
                cli.git(&["stash", "drop", "--quiet"])?;
            }
            Err(error)
        }
    }
}

/// Applies the stash at `sha`, with what was staged staged again when nothing is staged now
/// and Git can do that. Popping drops it after, unless it conflicts, when Git leaves the
/// conflicted files to resolve and the stash is kept.
pub(crate) fn restore(cli: &Runner<'_>, sha: &str, restore: Restore) -> Result<Restored> {
    // Git applies a stash that was dropped, as long as its commit is still around.
    position(cli, sha)?;
    let conflicted = conflicts::any(cli)?;
    let status = || cli.git(&["status", "--porcelain=v2", "-z"]);
    let before = status()?;
    // `--index` unstages what's staged on its way to refusing.
    let staged = !cli
        .git(&["diff", "--cached", "--name-only", "-z"])?
        .is_empty();
    let whole = !new_file_in_the_way(cli, sha);
    let mut applied = if staged {
        cli.git(&["stash", "apply", "--quiet", sha])
    } else {
        cli.git(&["stash", "apply", "--quiet", "--index", sha])
    };
    // `--index` fails when the staged changes don't apply, and then Git may have changed nothing.
    if applied.is_err() && !staged && status()? == before {
        applied = cli.git(&["stash", "apply", "--quiet", sha]);
    }
    match applied {
        Ok(_) => {
            if restore == Restore::Pop {
                drop_stash(cli, sha)?;
            }
            Ok(Restored::Clean)
        }
        Err(_) if conflicts::stopped_on(cli, conflicted)? => Ok(Restored::Conflicted {
            merged: settling::merged(cli).map(Into::into),
            whole,
        }),
        Err(error) => Err(error),
    }
}

/// Whether something is where the stash at `sha` has an untracked file, which Git then leaves out.
/// Those are in its third parent, when it has any.
fn new_file_in_the_way(cli: &Runner<'_>, sha: &str) -> bool {
    let untracked = format!("{sha}^3");
    let listed = cli.git(&[
        "ls-tree",
        "-r",
        "-z",
        "--name-only",
        "--full-tree",
        &untracked,
    ]);
    let listed = listed.unwrap_or_default();
    let mut paths = listed.split(|&byte| byte == 0).filter(|it| !it.is_empty());
    let free = |path: &&[u8]| match cli.dir().join(parse::os_string(path)).symlink_metadata() {
        Ok(_) => false,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    };
    !paths.all(|path| free(&path))
}

pub(crate) fn drop_stash(cli: &Runner<'_>, sha: &str) -> Result<()> {
    let position = position(cli, sha)?;
    cli.git(&["stash", "drop", "--quiet", &position]).map(drop)
}

/// Where the stash at `sha` is in the list, as `stash@{n}`, which Git drops by. Another stash
/// made since moves it. One made between this and the drop would move it too, but Git can't drop
/// by sha.
fn position(cli: &Runner<'_>, sha: &str) -> Result<String> {
    let listed = cli.git(&["stash", "list", "--format=%H %gd"])?;
    let listed = String::from_utf8_lossy(&listed);
    let position = listed
        .lines()
        .find_map(|line| line.strip_prefix(sha)?.strip_prefix(' '));
    match position {
        Some(position) => Ok(position.to_owned()),
        None => bail!("there's no stash {}", model::short_sha(sha)),
    }
}

#[cfg(test)]
mod tests;
