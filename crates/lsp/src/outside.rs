//! Files outside the worktree that a server finds a definition in, such as the standard library's
//! or a dependency's, which Tarkka shows to read.
//!
//! A server in a sandbox says which file, and what a pull request runs there can lie, or plant a
//! link. So what's read is only ever shown to the user, and never sent to the server, which reads
//! the file itself if it may.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use model::SuppliedFile;
use sandbox::folders::read_file_itself;

use crate::uri;

/// No source file is longer, in bytes.
const LONGEST: u64 = 32 * 1024 * 1024;

/// The file at `uri`, and its text. Fails when it isn't one on this computer.
pub(crate) fn file(uri: &str) -> Result<(SuppliedFile, String)> {
    let path = uri::path(uri).with_context(|| format!("{uri} isn't a file"))?;
    let text = read(&path)?;
    let name = (path.file_name()).with_context(|| format!("{uri} has no name"))?;
    let file = SuppliedFile {
        id: uri.to_owned().into(),
        name: name.to_string_lossy().into_owned().into(),
        from: from(&path).into(),
    };
    Ok((file, text))
}

fn read(path: &Path) -> Result<String> {
    // Opening one on a share would sign the user in to whichever computer it names.
    let is_local = match path.components().next() {
        #[cfg(windows)]
        Some(Component::Prefix(prefix)) => {
            matches!(prefix.kind(), std::path::Prefix::Disk(_))
        }
        #[cfg(unix)]
        Some(Component::RootDir) => true,
        _ => false,
    };
    if !is_local {
        bail!("{} isn't on this computer", path.display());
    }
    let about = fs::symlink_metadata(path)?;
    // Opening a pipe would wait for something to write to it.
    if !about.is_file() || about.len() > LONGEST {
        bail!("{} isn't a source file", path.display());
    }
    let bytes = read_file_itself(path).with_context(|| format!("{} is a link", path.display()))?;
    Ok(String::from_utf8(bytes)?)
}

/// The package the file at `path` is in, as far as where it is says, or else its folder.
fn from(path: &Path) -> String {
    let parts: Vec<_> = (path.components())
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    let after = |folders: &[&str]| {
        let mut runs = parts.windows(folders.len());
        let at =
            runs.rposition(|it| it.iter().zip(folders).all(|(part, folder)| part == folder))?;
        // Not the file itself.
        parts[..parts.len() - 1].get(at + folders.len()..)
    };
    if let Some([library, ..]) = after(&["rustlib", "src", "rust", "library"]) {
        return format!("{library}, Rust's standard library");
    }
    if let Some([_, package, ..]) = after(&["registry", "src"]) {
        // A version can have a hyphen in it too, but starts with a digit.
        let mut hyphens = package.match_indices('-').map(|(at, _)| at);
        let version =
            hyphens.find(|at| package[at + 1..].starts_with(|it: char| it.is_ascii_digit()));
        return match version {
            Some(at) => format!("{} {}", &package[..at], &package[at + 1..]),
            None => package.to_string(),
        };
    }
    match after(&["node_modules"]) {
        Some([scope, package, ..]) if scope.starts_with('@') => format!("{scope}/{package}"),
        Some([package, ..]) => package.to_string(),
        _ => (path.parent().map(PathBuf::from))
            .unwrap_or_default()
            .display()
            .to_string(),
    }
}

#[cfg(test)]
mod tests;
