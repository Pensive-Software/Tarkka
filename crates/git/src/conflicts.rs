//! What Git's index keeps of conflicts: whether a command stopped on any, the files a merge stopped
//! on, each side of one, making a settled one conflicted again, putting one back as it was, and
//! taking all of one from a side.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};
use model::{ConflictSide, ConflictSides, Version, git_order};

use crate::{
    command::Runner,
    merge, parse, staging,
    versions::{Blob, blobs},
};

/// Whether the index has a conflict left to resolve.
pub(crate) fn any(cli: &Runner<'_>) -> Result<bool> {
    Ok(!cli.git(&["ls-files", "--unmerged"])?.is_empty())
}

/// Whether a command that failed stopped on conflicts: it left some where `before` says there
/// were none. Git refuses outright when conflicts are left already.
pub(crate) fn stopped_on(cli: &Runner<'_>, before: bool) -> Result<bool> {
    Ok(!before && any(cli)?)
}

/// Every file the merge in progress stopped on, settled or not, in the order Git lists files.
/// Without a merge in progress it can name files the last one stopped on, since committing leaves
/// Git's record of them.
pub(crate) fn files(cli: &Runner<'_>) -> Result<Vec<PathBuf>> {
    let listed = cli.git(&[parse::CONFLICTS, LEFT_AND_SETTLED].concat())?;
    let mut files: Vec<_> = parse::conflicts(&listed).map(|it| it.path).collect();
    files.sort_by(|a, b| git_order(a).cmp(git_order(b)));
    files.dedup();
    Ok(files)
}

/// The file at `path` as each branch has it and as both started from it, whether its conflict is
/// left or settled. A side that deleted the file has no entry, nor does the base of one that both
/// added.
pub(crate) fn sides(cli: &Runner<'_>, path: &Path) -> Result<ConflictSides> {
    let listed = list(cli, LEFT_AND_SETTLED, path)?;
    let entries: Vec<_> = parse::conflicts(&listed).collect();
    if entries.is_empty() {
        bail!("{} has no conflict in the index", path.display());
    }
    let side = |side| match entries.iter().find(|entry| entry.side == side) {
        Some(parse::Conflicting { id, .. }) => blobs(cli, &[Blob { id, path }]).remove(0),
        None => Ok(Version::Missing),
    };
    Ok(ConflictSides {
        base: side(ConflictSide::Base)?,
        ours: side(ConflictSide::Ours)?,
        theirs: side(ConflictSide::Theirs)?,
    })
}

/// Makes the file at `path` conflicted again if it's settled, and leaves its text on disk. One that
/// a side deleted and that's gone is checked out as the other side has it. It puts back the
/// entries Git kept when the file was settled, since before Git 2.43 `git update-index --unresolve`
/// can't bring back a file that was settled by deleting it.
pub(crate) fn reopen(cli: &Runner<'_>, path: &Path) -> Result<()> {
    let only_side = put_back(cli, path)?;
    let gone = cli.dir().join(path).symlink_metadata().is_err();
    match only_side.filter(|_| gone) {
        Some(stage) => check_out(cli, &["checkout-index", stage], path),
        None => Ok(()),
    }
}

/// [`reopen`], and writes the file as the merge left it over whatever is on disk: with its conflict
/// in it, or as the side that kept it has it. Git calls the sides `ours` and `theirs` in it, since
/// it no longer knows what was merged.
pub(crate) fn restart(cli: &Runner<'_>, path: &Path) -> Result<()> {
    match put_back(cli, path)? {
        Some(stage) => check_out(cli, &["checkout-index", "--force", stage], path),
        None => check_out(cli, &["--literal-pathspecs", "checkout", "--merge"], path),
    }
}

/// Settles the file at `path` as `side` has it, whatever is on disk: checked out and staged, or
/// deleted when that side deleted it.
pub(crate) fn take(cli: &Runner<'_>, path: &Path, side: ConflictSide) -> Result<()> {
    let only_side = put_back(cli, path)?;
    let stage = match side {
        ConflictSide::Ours => "--stage=2",
        ConflictSide::Base => "--stage=1",
        ConflictSide::Theirs => "--stage=3",
    };
    if only_side.is_some_and(|only| only != stage) {
        return staging::delete(cli, path);
    }
    check_out(cli, &["checkout-index", "--force", stage], path)?;
    staging::set_staged(cli, &[path.to_path_buf()], true)
}

/// Puts back the index's entries for the conflict of the file at `path`, and says which one it has
/// alone, as an argument, when a side deleted it. Git keeps the entries of a settled file past the
/// commit, where they no longer are a conflict.
fn put_back(cli: &Runner<'_>, path: &Path) -> Result<Option<&'static str>> {
    let which = match merge::in_progress(cli) {
        Some(_) => LEFT_AND_SETTLED,
        None => &["--unmerged"],
    };
    let kept = list(cli, which, path)?;
    let Some(input) = parse::put_back(&kept) else {
        bail!("{} has no conflict in the index", path.display());
    };
    cli.git_with_input(&["update-index", "-z", "--index-info"], Some(&input))?;
    let sides: Vec<_> = parse::conflicts(&kept).map(|it| it.side).collect();
    let has = [ConflictSide::Ours, ConflictSide::Theirs].map(|side| sides.contains(&side));
    Ok(match has {
        [true, false] => Some("--stage=2"),
        [false, true] => Some("--stage=3"),
        _ => None,
    })
}

fn check_out(cli: &Runner<'_>, command: &[&str], path: &Path) -> Result<()> {
    let args = command.iter().chain(&["--"]).map(OsString::from);
    cli.git(&args.chain([path.into()]).collect::<Vec<_>>())
        .map(drop)
}

const LEFT_AND_SETTLED: &[&str] = &["--unmerged", "--resolve-undo"];

/// Lists what `which` asks for of the file at `path`.
fn list(cli: &Runner<'_>, which: &[&str], path: &Path) -> Result<Vec<u8>> {
    let args = [parse::CONFLICTS, which, &["--"]].concat();
    let args = args.into_iter().map(OsString::from);
    cli.git(&args.chain([path.into()]).collect::<Vec<_>>())
}
