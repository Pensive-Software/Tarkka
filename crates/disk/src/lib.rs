//! Reads and writes the text files backends keep on disk, the same way for each backend.

use std::{
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};
use model::{FolderContents, TomlFile};

/// Each `.toml` file in `folder`, sorted by name. Links are followed, unreadable files are left
/// out, and a folder that doesn't exist has none.
pub fn toml_files(folder: &Path) -> Result<Vec<TomlFile>> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    let mut files: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "toml")
        })
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy();
            Some(TomlFile::new(name, fs::read_to_string(&path).ok()?))
        })
        .collect();
    files.sort();
    Ok(files)
}

/// What's directly in the folder at `path` in the folder at `root`. As in Git's lists, a link is a
/// file, and what's neither a file, a folder nor a link is left out, such as a socket.
pub fn read_folder(root: &Path, path: &Path) -> Result<FolderContents> {
    let mut contents = FolderContents::default();
    for entry in fs::read_dir(root.join(path))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let inside = path.join(entry.file_name());
        if kind.is_dir() {
            contents.folders.push(inside);
        } else if kind.is_file() || kind.is_symlink() {
            contents.files.push(inside);
        }
    }
    Ok(contents)
}

/// Replaces the file at `path` in one step, so a crash never leaves half of it. A symlink's
/// target is replaced, even one that doesn't exist yet, so the link survives, and the file keeps
/// its permissions. A new file is created with the default permissions, along with any folder it
/// needs.
pub fn replace_file(path: &Path, contents: impl AsRef<[u8]>) -> Result<()> {
    let target = link_target(path);
    let folder = target
        .parent()
        .with_context(|| format!("{} has no folder", target.display()))?;
    let Ok(metadata) = fs::metadata(&target) else {
        fs::create_dir_all(folder)?;
        fs::write(&target, contents)?;
        return Ok(());
    };
    let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
    temporary.write_all(contents.as_ref())?;
    temporary
        .as_file()
        .set_permissions(metadata.permissions())?;
    temporary.as_file().sync_all()?;
    temporary.persist(&target)?;
    Ok(())
}

/// Creates an empty file at `path` in the folder at `root`, along with any folder it needs. Fails,
/// leaving it alone, when a file, folder or link is already there, and when a folder on the way is
/// a link, which could lead out of `root`. Errors name `path`, not `root`.
pub fn create_file(root: &Path, path: &Path) -> Result<()> {
    refuse_links_on_the_way(root, path)?;
    let full = root.join(path);
    let folder = full
        .parent()
        .with_context(|| format!("{} has no folder", path.display()))?;
    fs::create_dir_all(folder)
        .with_context(|| format!("Couldn't make the folders for {}", path.display()))?;
    match fs::File::create_new(&full) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            anyhow::bail!("{} already exists", path.display())
        }
        created => created
            .map(drop)
            .with_context(|| format!("Couldn't create {}", path.display())),
    }
}

/// Fails when a folder on the way from `root` to `path` is a link, which could lead out of `root`.
/// What's at `path` can be one itself.
pub fn refuse_links_on_the_way(root: &Path, path: &Path) -> Result<()> {
    let folders = path.ancestors().skip(1);
    for folder in folders.filter(|folder| !folder.as_os_str().is_empty()) {
        let metadata = fs::symlink_metadata(root.join(folder));
        if metadata.is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            anyhow::bail!("{} is a link", folder.display());
        }
    }
    Ok(())
}

/// Where `path` ends up after following its symlinks. Unlike `fs::canonicalize`, the end doesn't
/// have to exist.
pub fn link_target(path: &Path) -> PathBuf {
    let mut path = path.to_path_buf();
    // A loop of links stops here and fails when it's written.
    for _ in 0..32 {
        let Ok(target) = fs::read_link(&path) else {
            break;
        };
        path = match path.parent() {
            Some(folder) => folder.join(target),
            None => target,
        };
    }
    path
}

#[cfg(all(test, unix))]
mod tests;
