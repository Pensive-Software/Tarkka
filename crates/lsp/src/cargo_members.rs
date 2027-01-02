//! Names each member of a pull request's Cargo workspace that its `Cargo.toml` gives as a pattern,
//! such as `crates/*`, in the copy of it in the pull request's files.
//!
//! Cargo looks for what a pattern matches by checking each folder from the drive's root down, and
//! on Windows a sandbox isn't told that one it may not read is there. So Cargo finds no members,
//! and rust-analyzer loads nothing. Only an administrator could let a sandbox see `C:\Users`, which
//! the files are mostly in. Git writes the file again before the folder's next use.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};
use sandbox::folders::read_file_itself;
use toml_edit::{DocumentMut, Item, Value};

const MANIFEST: &str = "Cargo.toml";

/// Names the members in the workspace at `files`, or, as rust-analyzer looks for one, in each of
/// the folders in it when it isn't one itself.
pub(crate) fn name_each(files: &Path) -> Result<()> {
    if files.join(MANIFEST).exists() {
        return name_in(files);
    }
    for entry in fs::read_dir(files)?.flatten() {
        if entry.file_type()?.is_dir() {
            name_in(&entry.path())?;
        }
    }
    Ok(())
}

fn name_in(root: &Path) -> Result<()> {
    let manifest = root.join(MANIFEST);
    // Not through a link, which a pull request could make to a file of the user's.
    let Some(text) = read_file_itself(&manifest) else {
        return Ok(());
    };
    // One Cargo can't read either, which it says better.
    let Some(mut document) =
        (String::from_utf8(text).ok()).and_then(|text| text.parse::<DocumentMut>().ok())
    else {
        return Ok(());
    };
    let Some(workspace) = (document.get_mut("workspace")).and_then(Item::as_table_like_mut) else {
        return Ok(());
    };
    // Cargo would take one it names over one it leaves out.
    let left_out: Vec<PathBuf> = (workspace.get("exclude").and_then(Item::as_array))
        .into_iter()
        .flatten()
        .filter_map(|path| Some(root.join(path.as_str()?)))
        .collect();
    let mut changed = false;
    for key in ["members", "default-members"] {
        let Some(members) = workspace.get_mut(key).and_then(Item::as_array_mut) else {
            continue;
        };
        if !members.iter().any(is_pattern) {
            continue;
        }
        let mut named = toml_edit::Array::new();
        for member in members.iter() {
            match member.as_str().filter(|_| is_pattern(member)) {
                Some(pattern) => named.extend(matches(root, pattern, &left_out)),
                None => named.push(member.clone()),
            }
        }
        *members = named;
        changed = true;
    }
    if changed {
        fs::write(&manifest, document.to_string())
            .with_context(|| format!("Couldn't write {}", manifest.display()))?;
    }
    Ok(())
}

fn is_pattern(member: &Value) -> bool {
    member
        .as_str()
        .is_some_and(|it| it.contains(['*', '?', '[']))
}

/// The folders of packages in `root` that `pattern` matches, relative to it, but for those in
/// `left_out`.
fn matches(root: &Path, pattern: &str, left_out: &[PathBuf]) -> Vec<String> {
    // One that leaves the files would tell the sandbox what's there.
    if pattern.split(['/', '\\']).any(|part| part == "..") || Path::new(pattern).has_root() {
        return Vec::new();
    }
    let Some(at) = root.to_str() else {
        return Vec::new();
    };
    let found = glob::glob(&format!("{}/{pattern}", glob::Pattern::escape(at)));
    (found.into_iter().flatten().flatten())
        .filter(|folder| folder.join(MANIFEST).is_file())
        .filter(|folder| !left_out.iter().any(|left_out| folder.starts_with(left_out)))
        .filter_map(|folder| {
            let inside = folder.strip_prefix(root).ok()?.to_str()?;
            Some(inside.replace('\\', "/"))
        })
        .collect()
}

#[cfg(test)]
mod tests;
