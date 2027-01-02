//! The folders Tarkka gives a sandbox of its own for each repository or worktree, so what one's
//! code leaves there can't reach another's.

use std::{
    fs,
    io::Read as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};

use crate::{own_folder, path_key};

/// What ends the name of the file beside each of a sandbox's folders for a repository or
/// worktree, which names it. It's beside the folder rather than in it, where the sandbox could
/// change it.
pub const RECORD: &str = "of";

/// The folder in `folders` for `of`, a repository or worktree, which it makes, with a record
/// beside it of what it's for, so it can be removed once that's gone.
pub fn record(folders: &Path, of: &Path) -> Result<PathBuf> {
    let key = path_key(of);
    let folder = folders.join(&key);
    own_folder(&folder)?;
    if let Some(path) = of.to_str() {
        let record = folders.join(format!("{key}.{RECORD}"));
        fs::write(&record, path).with_context(|| format!("Couldn't write {}", record.display()))?;
    }
    Ok(folder)
}

/// The repository `worktree` is a worktree of, which names the folders its worktrees share: its
/// Git folder, which every worktree of it shares, or the worktree itself when it has none.
pub fn repository(worktree: &Path) -> PathBuf {
    let dot_git = worktree.join(".git");
    let common = if dot_git.is_dir() {
        Some(dot_git)
    } else {
        // A linked worktree's `.git` is a file that names its folder in the repository's, which
        // names the repository's.
        fs::read_to_string(&dot_git).ok().and_then(|text| {
            let own = worktree.join(text.strip_prefix("gitdir:")?.trim());
            let common = fs::read_to_string(own.join("commondir")).ok()?;
            Some(own.join(common.trim()))
        })
    };
    let common = common.unwrap_or_else(|| worktree.to_path_buf());
    fs::canonicalize(&common).unwrap_or(common)
}

/// Removes each folder in `folders` whose record names a repository or worktree that's gone,
/// with its record and what else beside it starts with its name. One without a record is kept.
pub fn prune(folders: &Path) {
    let Ok(entries) = fs::read_dir(folders) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let record = folders.join(format!("{name}.{RECORD}"));
        // Earlier versions kept it in the folder, where the worst a sandbox can do with it is
        // have its own folder removed.
        let of = fs::read_to_string(&record).ok().or_else(|| {
            let old = read_file_itself(&entry.path().join("worktree"))?;
            String::from_utf8(old).ok()
        });
        let Some(of) = of else {
            continue;
        };
        if gone(Path::new(&of)) {
            remove(folders, name);
        }
    }
}

/// Removes the folder in `folders` for `of`, a repository or worktree, if it has one, with what's
/// beside it that starts with its name.
pub fn forget(folders: &Path, of: &Path) {
    let name = path_key(of);
    if folders.join(&name).exists() {
        remove(folders, &name);
    }
}

/// Removes the folder `name` in `folders`, and what's beside it that starts with its name, such as
/// its record.
fn remove(folders: &Path, name: &str) {
    fs::remove_dir_all(folders.join(name)).ok();
    let beside = format!("{name}.");
    for entry in fs::read_dir(folders).into_iter().flatten().flatten() {
        if (entry.file_name().to_str()).is_some_and(|name| name.starts_with(&beside)) {
            fs::remove_file(entry.path()).ok();
        }
    }
}

/// Whether nothing is at `path`, as far as can be told. One on a drive or share that isn't there
/// now, as when it's unplugged, may come back.
fn gone(path: &Path) -> bool {
    let root = path.ancestors().last().unwrap_or(path);
    matches!(path.try_exists(), Ok(false)) && matches!(root.try_exists(), Ok(true))
}

/// The bytes of the file at `path`, unless it's a link, which isn't followed, or not a file.
pub fn read_file_itself(path: &Path) -> Option<Vec<u8>> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
    // FILE_FLAG_OPEN_REPARSE_POINT, which opens a link rather than what it leads to.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
    let mut file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}
