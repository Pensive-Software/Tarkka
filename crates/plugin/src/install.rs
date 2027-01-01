//! Folders filled from an archive in the cache, shared by every running Tarkka: each appears whole
//! or not at all, is filled by one Tarkka at a time, and isn't removed while any Tarkka uses it.
//!
//! A lock file beside each folder arranges that. Filling or removing the folder takes the lock
//! alone, and using it shares the lock. The lock files stay, as removing one that another Tarkka
//! just opened would leave the two holding different locks.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail};
use sha2::{Digest as _, Sha256};

/// How long to wait for another Tarkka filling the same folder.
pub(crate) const LOCK_WAIT: Duration = Duration::from_secs(180);
/// The file in a filled folder that holds the stamp it was filled with.
const COMPLETE: &str = ".complete";
/// What starts the name of a folder that's still being filled, before the name it will have. Only
/// whoever holds that folder's lock has one, so one that's there without it was left by a Tarkka
/// that was stopped.
const STAGING: &str = ".install-";

/// A folder in use, which no Tarkka removes until every copy of this is dropped.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    _lock: Arc<File>,
}

/// Whether `folder` was filled with `stamp`.
fn is_complete(folder: &Path, stamp: &str) -> bool {
    fs::read_to_string(folder.join(COMPLETE)).is_ok_and(|found| found == stamp)
}

/// Fills `destination` by calling `fill` with an empty folder and then with a folder for its own
/// files, unless it was already filled with `stamp` and `is_whole` says nothing is missing.
///
/// `fill` gets the folder that becomes `destination`, and one beside it for what it needs on the
/// way, such as a download, which is removed afterwards.
pub fn once(
    destination: &Path,
    stamp: &str,
    is_whole: impl Fn(&Path) -> bool,
    fill: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<()> {
    once_within(LOCK_WAIT, destination, stamp, is_whole, fill)
}

fn once_within(
    limit: Duration,
    destination: &Path,
    stamp: &str,
    is_whole: impl Fn(&Path) -> bool,
    fill: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<()> {
    let ready = || is_complete(destination, stamp) && is_whole(destination);
    if ready() {
        return Ok(());
    }
    let parent = destination
        .parent()
        .context("the folder to install in has no parent")?;
    fs::create_dir_all(parent).with_context(|| format!("Couldn't make {}", parent.display()))?;
    let lock = open_lock(destination)?;
    wait(limit, || lock.try_lock())?;
    // Another Tarkka may have finished it meanwhile.
    if ready() {
        return Ok(());
    }
    let name = staging(destination)?;
    if name.exists() {
        fs::remove_dir_all(&name)?;
    }
    let staging = tempfile::Builder::new()
        .prefix(name.file_name().unwrap_or_default())
        .rand_bytes(0)
        .tempdir_in(parent)?;
    let (whole, workspace) = (staging.path().join("whole"), staging.path().join("work"));
    fs::create_dir(&whole)?;
    fs::create_dir(&workspace)?;
    fill(&whole, &workspace)?;
    if !is_whole(&whole) {
        bail!("the archive is missing files");
    }
    fs::write(whole.join(COMPLETE), stamp)?;
    // Only one that's incomplete, or was filled with something else, is ever replaced.
    if destination.exists() {
        fs::remove_dir_all(destination)?;
    }
    fs::rename(whole, destination)?;
    Ok(())
}

/// Holds `destination` if it was filled with `stamp`.
pub(crate) fn hold(destination: &Path, stamp: &str) -> Result<Option<Held>> {
    if !is_complete(destination, stamp) {
        return Ok(None);
    }
    let lock = open_lock(destination)?;
    wait(LOCK_WAIT, || lock.try_lock_shared())?;
    // It could have been removed before the lock was taken.
    Ok(is_complete(destination, stamp).then(|| Held {
        _lock: Arc::new(lock),
    }))
}

/// Does what [`once`] does, then holds `destination`. It waits at most `limit` for another Tarkka
/// filling it.
pub(crate) fn once_held(
    limit: Duration,
    destination: &Path,
    stamp: &str,
    is_whole: impl Fn(&Path) -> bool,
    mut fill: impl FnMut(&Path, &Path) -> Result<()>,
) -> Result<Held> {
    // Another Tarkka can remove it between the two, though hardly twice.
    for _ in 0..3 {
        once_within(limit, destination, stamp, &is_whole, &mut fill)?;
        if let Some(held) = hold(destination, stamp)? {
            return Ok(held);
        }
    }
    bail!("another Tarkka keeps removing {}", destination.display())
}

/// Removes the folders in `parent` that no Tarkka holds, except those in `keep`, and what's left of
/// filling any that was cut short.
pub(crate) fn prune(parent: &Path, keep: &[PathBuf]) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for folder in entries.flatten().map(|entry| entry.path()) {
        if !folder.is_dir() || keep.contains(&folder) {
            continue;
        }
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        if let Some(destination) = name.strip_prefix(STAGING) {
            if let Ok(lock) = open_lock(&parent.join(destination))
                && lock.try_lock().is_ok()
            {
                fs::remove_dir_all(&folder).ok();
            }
            continue;
        }
        if let Ok(lock) = open_lock(&folder)
            && lock.try_lock().is_ok()
        {
            // First, so what's left if this is cut short doesn't look whole.
            fs::remove_file(folder.join(COMPLETE)).ok();
            fs::remove_dir_all(&folder).ok();
        }
    }
}

/// Where `destination` is filled before it's moved into place.
fn staging(destination: &Path) -> Result<PathBuf> {
    let mut name = std::ffi::OsString::from(STAGING);
    name.push(
        destination
            .file_name()
            .context("the folder to install in has no name")?,
    );
    Ok(destination.with_file_name(name))
}

fn open_lock(destination: &Path) -> Result<File> {
    let mut name = destination
        .file_name()
        .context("the folder to install in has no name")?
        .to_owned();
    name.push(".lock");
    let path = destination.with_file_name(name);
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .with_context(|| format!("Couldn't open {}", path.display()))
}

fn wait(limit: Duration, lock: impl Fn() -> Result<(), fs::TryLockError>) -> Result<()> {
    let started = Instant::now();
    loop {
        match lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) if started.elapsed() < limit => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => bail!("Couldn't lock the cache: {error}"),
        }
    }
}

/// Copies `reader` to `writer`, failing once it's more than `limit` bytes. Returns how many it
/// was.
pub fn copy_limited(mut reader: impl Read, writer: &mut impl Write, limit: u64) -> Result<u64> {
    let mut total = 0;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            return Ok(total);
        }
        total += count as u64;
        if total > limit {
            bail!("it's larger than allowed");
        }
        writer.write_all(&buffer[..count])?;
    }
}

/// The SHA-256 of the file at `path`, in lowercase hex.
pub(crate) fn sha256(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

/// The SHA-256 of `bytes`, in lowercase hex.
pub(crate) fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The folder in `parent` for what has the hash `sha256`. It's part of the hash, as Windows limits
/// how long a path can be.
pub(crate) fn named_by_hash(parent: &Path, sha256: &str) -> PathBuf {
    parent.join(sha256.get(..32).unwrap_or(sha256))
}

#[cfg(test)]
mod tests;
