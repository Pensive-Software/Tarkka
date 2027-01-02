//! The links one program puts in a folder whose files another writes, such as those to installed
//! packages among the files Git checked out. Writing or removing a file through one would change
//! what it leads to, so they're listed beside the folder, and removed before its files change.

use std::{
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};

/// The file beside `folder` that lists what was put in it, a path on each line.
fn list(folder: &Path) -> PathBuf {
    folder.with_added_extension("links")
}

/// Lists `paths`, links that are about to be made in `folder` and the folders made to hold them,
/// each relative to it and after the folder it's in. List them before making them, so one that's
/// made is always listed.
pub fn list_links(folder: &Path, paths: &[PathBuf]) -> Result<()> {
    let list = list(folder);
    let lines: Option<Vec<_>> = paths.iter().map(|path| path.to_str()).collect();
    let lines = lines.context("a link's name isn't UTF-8")?;
    anyhow::ensure!(
        !lines.iter().any(|line| line.contains('\n')),
        "a link's name has a line break"
    );
    fs::write(&list, lines.join("\n")).with_context(|| format!("Couldn't write {}", list.display()))
}

/// Removes the links listed for `folder`, not what they lead to, and the folders made to hold them
/// that are then empty.
pub fn remove_links(folder: &Path) -> Result<()> {
    let list = list(folder);
    let listed = match fs::read_to_string(&list) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        listed => listed.with_context(|| format!("Couldn't read {}", list.display()))?,
    };
    // Each folder after what's in it.
    for path in listed.lines().rev() {
        let path = folder.join(path);
        match fs::symlink_metadata(&path) {
            Ok(found) if found.is_symlink() => remove_link(&path)
                .with_context(|| format!("Couldn't remove the link {}", path.display()))?,
            // Something else may be in it since, which stays.
            Ok(found) if found.is_dir() => drop(fs::remove_dir(&path)),
            _ => {}
        }
    }
    fs::remove_file(&list).with_context(|| format!("Couldn't remove {}", list.display()))
}

/// Windows removes a link to a folder as a folder.
fn remove_link(path: &Path) -> io::Result<()> {
    if cfg!(windows) {
        fs::remove_dir(path).or_else(|_| fs::remove_file(path))
    } else {
        fs::remove_file(path)
    }
}
