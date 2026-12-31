//! Stages the opposite of a commit with `git revert`, and takes only that back again.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use model::Reverted;

use crate::{command::Runner, conflicts, merge, parse, settling, staging};

pub(crate) fn revert(cli: &Runner<'_>, sha: &str) -> Result<Reverted> {
    if is_mid_sequence(cli)? {
        bail!("a merge, or a run of cherry-picks or reverts, has to be finished first");
    }
    // Fails with a conflict left.
    let before = staged_tree(cli)?;
    // A branch's first commit has no parent, and deleted nothing.
    let deleted = differing(cli, &format!("{sha}^1"), sha, &["--diff-filter=D"]);
    if let Some(path) = in_the_way(cli, &deleted.unwrap_or_default(), &before)? {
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

/// What's in the way of putting back `paths`, other than what's in `tree`: something at the path,
/// or a file where one of its folders would be. Git writes over it when it's ignored.
fn in_the_way<'a>(
    cli: &Runner<'_>,
    paths: impl IntoIterator<Item = &'a PathBuf>,
    tree: &str,
) -> Result<Option<PathBuf>> {
    let tracked = files_of(cli, tree)?;
    let is_tracked =
        |at: &Path| (tracked.iter()).any(|file| file.starts_with(at) || at.starts_with(file));
    let is_there = |at: &Path| {
        cli.dir()
            .join(at)
            .symlink_metadata()
            .is_ok_and(|it| !it.is_dir())
    };
    let blocking = |path: &'a PathBuf| {
        let file = path.ancestors().filter(|at| is_there(at)).last();
        file.or_else(|| holds_files(&cli.dir().join(path)).then_some(path))
    };
    let mut blocking = paths.into_iter().filter_map(blocking);
    Ok(blocking.find(|at| !is_tracked(at)).map(Path::to_owned))
}

/// Whether the folder has anything in it, unless it's a submodule's, which Git leaves alone.
fn holds_files(folder: &Path) -> bool {
    let mut files = fs::read_dir(folder).into_iter().flatten();
    files.next().is_some() && !folder.join(".git").exists()
}

/// The first of `paths`, which the revert changed, that's not on disk as the revert left it, apart
/// from the ones that conflicted, or what's now in the way of one it deleted.
fn edited_since(
    cli: &Runner<'_>,
    Reverted { before, after, .. }: &Reverted,
    paths: &HashSet<PathBuf>,
    conflicted: &[PathBuf],
) -> Result<Option<PathBuf>> {
    let deleted = differing(cli, before, after, &["--diff-filter=D"])?;
    // A submodule's folder stays at the commit it was at, whatever is staged.
    let edited = [
        "diff-index",
        "-z",
        "--name-only",
        "--ignore-submodules=all",
        after,
    ];
    let edited = listed(cli, &edited)?;
    let paths = paths.iter().filter(|path| !conflicted.contains(path));
    let (deleted, mut left): (Vec<_>, Vec<_>) = paths.partition(|path| deleted.contains(*path));
    left.retain(|path| edited.contains(*path));
    match left.first() {
        Some(path) => Ok(Some(path.to_path_buf())),
        None => in_the_way(cli, deleted, after),
    }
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

/// Whether Git has a merge to finish, or commits left to cherry-pick or revert, which [`forget`]
/// would drop.
fn is_mid_sequence(cli: &Runner<'_>) -> Result<bool> {
    let paths = ["--git-path", "sequencer", "--git-path", "MERGE_HEAD"];
    let paths = cli.git(&[&["rev-parse"], &paths[..]].concat())?;
    let paths = String::from_utf8_lossy(&paths);
    Ok(paths.lines().any(|path| cli.dir().join(path).exists()))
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
