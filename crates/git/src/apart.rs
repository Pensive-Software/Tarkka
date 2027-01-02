//! Puts a commit's files in a folder apart from every worktree, for a language server to read.
//!
//! In the folder it's given, each checkout `n` has its files in `n`, the index that says what Git
//! wrote there in `n.index`, and a lock in `n.lock`, which is held while the checkout is used, by
//! this Tarkka or another. The lowest that's free is taken, so the next commit mostly finds the
//! last one's files and writes only what differs. Links a language server was given among them, to
//! the packages installed in the user's worktree, are removed first, so Git never writes through
//! one.
//!
//! It doesn't use `git worktree`, which would show the checkout among the user's worktrees, and put
//! a `.git` in it that leads a program in it to the repository.

use std::{
    ffi::OsString,
    fs::{self, File, TryLockError},
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use model::CheckedOut;

use crate::{command::Runner, repo_config};

/// More than anyone has pull requests open at once, so running out means the locks don't work.
const MOST: usize = 64;

/// What the repository's config could have Git run, or leave out, as it writes the files.
const SETTINGS: &[(&str, &str)] = &[
    ("core.hooksPath", "/dev/null"),
    ("core.fsmonitor", "false"),
    ("core.sparseCheckout", "false"),
    // It would keep part of the index in the repository.
    ("core.splitIndex", "false"),
    ("submodule.recurse", "false"),
    // The folder is deeper than most worktrees.
    ("core.longpaths", "true"),
];

/// `cli` writes in a trusted repository that has the commit `sha`.
pub(crate) fn check_out(cli: Runner<'_>, sha: &str, folder: &Path) -> Result<CheckedOut> {
    fs::create_dir_all(folder).with_context(|| format!("Couldn't make {}", folder.display()))?;
    let (held, files) = take_free(folder)?;
    disk::remove_links(&files)?;
    let index = files.with_extension("index");
    let unfinished = files.with_extension("unfinished");
    // After one was cut short, the index doesn't say what Git wrote.
    if unfinished.exists() || !index.exists() {
        remove(&index)?;
        match fs::remove_dir_all(&files) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("Couldn't clear {}", files.display()));
            }
            _ => {}
        }
    }
    // Only a Git that was killed can have left it, as the lock is held.
    remove(&files.with_extension("index.lock"))?;
    fs::create_dir_all(&files).with_context(|| format!("Couldn't make {}", files.display()))?;
    File::create(&unfinished)
        .with_context(|| format!("Couldn't write {}", unfinished.display()))?;

    let mut settings: Vec<_> = (SETTINGS.iter())
        .map(|&(key, value)| (OsString::from(key), value))
        .collect();
    settings.extend(repo_config::without_filters(&cli.git(repo_config::LIST)?));
    let cli = cli.apart(&files, &index, settings);
    // Files the last commit left are replaced or removed even if they were changed since.
    cli.git(&["read-tree", "--reset", "-u", &format!("{sha}^{{commit}}")])?;
    remove(&unfinished)?;
    Ok(CheckedOut {
        folder: files,
        held: Box::new(held),
    })
}

/// The lowest-numbered checkout in `folder` that's free, with its lock.
fn take_free(folder: &Path) -> Result<(File, PathBuf)> {
    for number in 0..MOST {
        let files = folder.join(number.to_string());
        let path = files.with_extension("lock");
        let lock = (File::options().create(true).truncate(false).write(true))
            .open(&path)
            .with_context(|| format!("Couldn't open {}", path.display()))?;
        match lock.try_lock() {
            Ok(()) => return Ok((lock, files)),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => {
                return Err(error).with_context(|| format!("Couldn't lock {}", path.display()));
            }
        }
    }
    bail!("all {MOST} checkouts in {} are in use", folder.display())
}

fn remove(file: &Path) -> Result<()> {
    match fs::remove_file(file) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).with_context(|| format!("Couldn't remove {}", file.display()))
        }
        _ => Ok(()),
    }
}
