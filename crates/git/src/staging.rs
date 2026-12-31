//! Moves whole files into Git's index, and back out to their committed state, or deletes one
//! or a folder from both the index and the disk.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};

use crate::command::Runner;

/// Stages all of each file at `paths`, relative to the worktree's root, or unstages it. A path can
/// be a file that was deleted, or, when unstaging, the old path of a rename.
pub(crate) fn set_staged(cli: &Runner<'_>, paths: &[PathBuf], staged: bool) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let command: &[&str] = if staged {
        &["add", "--all"]
    } else {
        // Unlike `git restore --staged`, `git reset` also works before the first commit.
        &["reset", "-q"]
    };
    git_on(cli, command, paths).map(drop)
}

/// Deletes the file or folder at `path` from the index and the disk. `git rm` is forced, since it
/// would refuse a file with edits outside a conflict, though it deletes one in a conflict. It
/// leaves what Git doesn't track.
pub(crate) fn delete(cli: &Runner<'_>, path: &Path) -> Result<()> {
    disk::refuse_links_on_the_way(cli.dir(), path)?;
    let args: [OsString; 8] = [
        "--literal-pathspecs".into(),
        "rm".into(),
        "-r".into(),
        "--quiet".into(),
        "--force".into(),
        "--ignore-unmatch".into(),
        "--".into(),
        path.into(),
    ];
    cli.git(&args)?;
    let full = cli.dir().join(path);
    let left = match full.symlink_metadata() {
        Ok(left) if left.is_dir() => fs::remove_dir_all(&full),
        Ok(_) => fs::remove_file(&full),
        Err(_) => return Ok(()),
    };
    left.with_context(|| format!("Couldn't delete {}", path.display()))
}

/// Runs `command` on the files at `paths`. They go to Git on its standard input, so any number
/// fits, and literally, so a name such as `*.rs` matches only itself.
pub(crate) fn git_on(cli: &Runner<'_>, command: &[&str], paths: &[PathBuf]) -> Result<Vec<u8>> {
    let from_stdin: &[&str] = &["--pathspec-from-file=-", "--pathspec-file-nul"];
    let args = [&["--literal-pathspecs"], command, from_stdin].concat();
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_os_str().as_encoded_bytes());
        input.push(0);
    }
    cli.git_with_input(&args, Some(&input))
}
