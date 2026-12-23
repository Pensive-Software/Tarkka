//! Whether Git stopped a command on conflicts, as a merge or a stash restore does when the
//! changes it brings in clash, and the versions of a file it stopped on.

use std::{ffi::OsString, path::Path};

use anyhow::{Result, bail};
use model::{ConflictSide, ConflictSides, Version};

use crate::{
    command::Runner,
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

/// The conflicted file at `path` as each branch has it and as both started from it, from the
/// index, where a side that deleted the file has no entry, nor the base of one that both added.
pub(crate) fn sides(cli: &Runner<'_>, path: &Path) -> Result<ConflictSides> {
    let unmerged = cli.git(&[
        OsString::from("ls-files"),
        "--unmerged".into(),
        "--".into(),
        path.into(),
    ])?;
    if unmerged.is_empty() {
        bail!("{} has no conflict in the index", path.display());
    }
    let side = |side| {
        let entry = index_entry(side, path);
        match cli.git(&[
            OsString::from("rev-parse"),
            "-q".into(),
            "--verify".into(),
            entry,
        ]) {
            Ok(id) => {
                let id = String::from_utf8_lossy(&id);
                let id = id.trim();
                blobs(cli, &[Blob { id, path }]).remove(0)
            }
            Err(_) => Ok(Version::Missing),
        }
    };
    Ok(ConflictSides {
        base: side(ConflictSide::Base)?,
        ours: side(ConflictSide::Ours)?,
        theirs: side(ConflictSide::Theirs)?,
    })
}

/// How Git names `side` of the conflicted file at `path` in the index, such as `:2:src/main.rs`
/// for ours. Git reads the path with forward slashes on every platform.
fn index_entry(side: ConflictSide, path: &Path) -> OsString {
    let stage = match side {
        ConflictSide::Base => 1,
        ConflictSide::Ours => 2,
        ConflictSide::Theirs => 3,
    };
    let mut entry = OsString::from(format!(":{stage}:"));
    for (nth, part) in path.components().enumerate() {
        if nth > 0 {
            entry.push("/");
        }
        entry.push(part);
    }
    entry
}
