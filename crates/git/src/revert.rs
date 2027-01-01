//! Stages the opposite of a commit with `git revert`, and takes only that back again.

use std::{
    cell::LazyCell,
    collections::HashSet,
    ffi::OsStr,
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
    let (deleted, added) = replaced(cli, &format!("{sha}^1"), sha).unwrap_or_default();
    if let Some(path) = in_the_way(cli, &deleted, &added, &before)? {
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
    // Git deletes no submodule while this conflicts.
    let gitmodules = had.iter().filter(|path| *path == Path::new(".gitmodules"));
    let gitmodules = gitmodules.cloned().collect();
    // Deleting a file last would take the one put back with it, if only the case of its name differs.
    for (command, paths) in [(&put_back, gitmodules), (&delete, new), (&put_back, had)] {
        if !paths.is_empty() {
            staging::git_on(cli, command, &paths)?;
        }
    }
    cli.git(&["update-index", "--clear-resolve-undo"])?;
    forget(cli)
}

/// What's in the way of putting back `paths` and isn't in `tree`: something at the path, or a file
/// where one of its folders would be. Git writes over it when it's ignored. The files `leaving` as
/// `paths` are put back don't count, and one can be at the path where the disk ignores case.
fn in_the_way<'a>(
    cli: &Runner<'_>,
    paths: impl IntoIterator<Item = &'a PathBuf>,
    leaving: &HashSet<PathBuf>,
    tree: &str,
) -> Result<Option<PathBuf>> {
    let tracked = files_of(cli, tree)?;
    let is_file = |at: &Path| {
        let found = cli.dir().join(at).symlink_metadata();
        found.is_ok_and(|it| !it.is_dir())
    };
    let leaving = LazyCell::new(|| {
        let leaving = leaving.intersection(&tracked);
        let on_disk = leaving.filter_map(|path| on_disk(cli, path));
        on_disk.collect::<HashSet<_>>()
    });
    for path in paths {
        let there = match path.ancestors().filter(|at| is_file(at)).last() {
            Some(file) => HashSet::from([file.to_owned()]),
            None => files_in(cli, path)?,
        };
        let untracked = |file: &PathBuf| !file.ancestors().any(|at| tracked.contains(at));
        let stays = |file: &PathBuf| on_disk(cli, file).is_none_or(|it| !leaving.contains(&it));
        if let Some(file) = (there.into_iter()).find(|file| untracked(file) && stays(file)) {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

/// The one path that every name for the file at `path` leads to. `None` for a link, which would lead
/// to another file.
fn on_disk(cli: &Runner<'_>, path: &Path) -> Option<PathBuf> {
    let path = cli.dir().join(path);
    let is_link = path.symlink_metadata().ok()?.is_symlink();
    path.canonicalize().ok().filter(|_| !is_link)
}

/// Every file in the folder at `path`, ignored ones too. None for a submodule's, which Git leaves
/// alone.
fn files_in(cli: &Runner<'_>, path: &Path) -> Result<HashSet<PathBuf>> {
    let folder = cli.dir().join(path);
    if !folder.is_dir() || folder.join(".git").exists() {
        return Ok(HashSet::new());
    }
    let list = [
        "--literal-pathspecs",
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--",
    ];
    let list = list.iter().map(OsStr::new).chain([path.as_os_str()]);
    listed(cli, &list.collect::<Vec<_>>())
}

/// The first of `paths`, which the revert changed, that's not on disk as the revert left it, apart
/// from the ones that conflicted, or what's now in the way of one it deleted.
fn edited_since(
    cli: &Runner<'_>,
    Reverted { before, after, .. }: &Reverted,
    paths: &HashSet<PathBuf>,
    conflicted: &[PathBuf],
) -> Result<Option<PathBuf>> {
    let (deleted, added) = replaced(cli, before, after)?;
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
        None => in_the_way(cli, deleted, &added, after),
    }
}

/// The files that only `from` has, and those that only `to` has.
fn replaced(
    cli: &Runner<'_>,
    from: &str,
    to: &str,
) -> Result<(HashSet<PathBuf>, HashSet<PathBuf>)> {
    let only = |filter| differing(cli, from, to, &[filter]);
    Ok((only("--diff-filter=D")?, only("--diff-filter=A")?))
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

fn listed(cli: &Runner<'_>, names: &[impl AsRef<OsStr>]) -> Result<HashSet<PathBuf>> {
    let listed = cli.git(names)?;
    let paths = listed.split(|&byte| byte == 0).filter(|it| !it.is_empty());
    Ok(paths.map(|path| parse::os_string(path).into()).collect())
}
