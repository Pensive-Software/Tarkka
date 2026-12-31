//! Stages the opposite of a commit with `git revert`, and takes only that back again.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use model::Reverted;

use crate::{command::Runner, conflicts, merge, parse, settling, staging};

pub(crate) fn revert(cli: &Runner<'_>, sha: &str) -> Result<Reverted> {
    // Fails with a conflict left.
    let before = staged_tree(cli)?;
    if let Some(path) = untracked_in_the_way(cli, sha, &before)? {
        bail!(
            "{} is in the way, and Git has no copy of it. Move it, then revert again. Nothing was \
             changed.",
            path.display()
        );
    }
    // A merge is undone against its first parent. Git takes the flag for any other commit too.
    let reverted = cli.git(&["revert", "--no-commit", "--mainline", "1", sha]);
    let conflicted = reverted.is_err();
    if conflicted && !conflicts::any(cli)? {
        return Err(reverted.unwrap_err());
    }
    let message = merge::prepared_message(cli).unwrap_or_default();
    let after = match conflicted {
        true => settling::merged(cli).unwrap_or_default(),
        false => {
            // Git would call a revert in progress until the next commit, and refuse to switch.
            forget(cli)?;
            staged_tree(cli)?
        }
    };
    if after == before && !conflicted {
        bail!("none of its changes are here any more");
    }
    Ok(Reverted {
        sha: sha.to_owned().into(),
        message: message.into(),
        before: before.into(),
        after: after.into(),
        conflicted,
    })
}

pub(crate) fn undo(cli: &Runner<'_>, reverted: &Reverted) -> Result<()> {
    let Reverted { before, after, .. } = reverted;
    let mut settled = Vec::new();
    if reverted.conflicted {
        if settling::merged(cli).as_deref() != Some(&**after) {
            bail!("the revert's conflicts were ended by something else");
        }
        settled = conflicts::files(cli)?;
    }
    // Without this, Git takes a file that was edited and put back for a changed one. It fails when
    // any file has edits, which is fine.
    cli.git(&["update-index", "-q", "--refresh"]).ok();
    let mut paths = differing(cli, before, after, &[])?;
    if let Some(path) = edited_since(cli, reverted, &paths, &settled)? {
        bail!("{} has changed since the revert", path.display());
    }
    if !reverted.conflicted {
        // `git revert --abort` would unstage everything else.
        let undo = ["read-tree", "-m", "-u", after, before];
        return cli.git(&undo).map(drop);
    }
    // Of a file that one side deleted, Git merged the other's, which can be the one from before.
    paths.extend(settled);
    let had = files_of(cli, before)?;
    let (had, new): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| had.contains(path));
    let source = format!("--source={before}");
    let put_back = ["restore", &source, "--staged", "--worktree"];
    // One that was settled by deleting it is gone already.
    let delete = ["rm", "--quiet", "--force", "--ignore-unmatch"];
    for (command, paths) in [(&put_back, had), (&delete, new)] {
        if !paths.is_empty() {
            staging::git_on(cli, command, &paths)?;
        }
    }
    cli.git(&["update-index", "--clear-resolve-undo"])?;
    forget(cli)
}

/// The first file that reverting the commit at `sha` would write over although it's not in the
/// `staged` tree. Git only refuses to when it isn't ignored.
fn untracked_in_the_way(cli: &Runner<'_>, sha: &str, staged: &str) -> Result<Option<PathBuf>> {
    let parent = format!("{sha}^1");
    // A branch's first commit has no parent, and deleted nothing.
    let mut paths = differing(cli, &parent, sha, &["--diff-filter=D"]).unwrap_or_default();
    paths.retain(|path| is_file(cli, path));
    if paths.is_empty() {
        return Ok(None);
    }
    let tracked = files_of(cli, staged)?;
    Ok(paths.into_iter().find(|path| !tracked.contains(path)))
}

/// The first of `paths`, which the revert changed, that's not on disk as the revert left it, apart
/// from the ones that conflicted.
fn edited_since(
    cli: &Runner<'_>,
    Reverted { before, after, .. }: &Reverted,
    paths: &HashSet<PathBuf>,
    conflicted: &[PathBuf],
) -> Result<Option<PathBuf>> {
    let deleted = differing(cli, before, after, &["--diff-filter=D"])?;
    let edited = listed(cli, &["diff-index", "-z", "--name-only", after])?;
    let changed = |path: &&PathBuf| match deleted.contains(*path) {
        true => is_file(cli, path),
        false => edited.contains(*path),
    };
    let mut paths = paths.iter().filter(|path| !conflicted.contains(path));
    Ok(paths.find(changed).cloned())
}

/// The files that differ between two trees, narrowed by `filter`, which is Git's own arguments.
fn differing(cli: &Runner<'_>, from: &str, to: &str, filter: &[&str]) -> Result<HashSet<PathBuf>> {
    let names = ["diff-tree", "-r", "-z", "--name-only", "--no-renames"];
    listed(cli, &[&names[..], filter, &[from, to]].concat())
}

fn files_of(cli: &Runner<'_>, tree: &str) -> Result<HashSet<PathBuf>> {
    listed(
        cli,
        &["ls-tree", "-r", "-z", "--name-only", "--full-tree", tree],
    )
}

/// Whether something other than a folder is at `path`.
fn is_file(cli: &Runner<'_>, path: &Path) -> bool {
    let found = cli.dir().join(path).symlink_metadata();
    found.is_ok_and(|it| !it.is_dir())
}

fn staged_tree(cli: &Runner<'_>) -> Result<String> {
    let tree = cli.git(&["write-tree"])?;
    Ok(String::from_utf8_lossy(&tree).trim().to_owned())
}

/// Has Git no longer call a revert in progress, whose files stay as they are.
fn forget(cli: &Runner<'_>) -> Result<()> {
    cli.git(&["revert", "--quit"]).map(drop)
}

fn listed(cli: &Runner<'_>, names: &[&str]) -> Result<HashSet<PathBuf>> {
    let listed = cli.git(names)?;
    let paths = listed.split(|&byte| byte == 0).filter(|it| !it.is_empty());
    Ok(paths.map(|path| parse::os_string(path).into()).collect())
}
