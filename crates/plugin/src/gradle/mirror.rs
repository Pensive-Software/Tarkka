//! The copy of a worktree its builds run in, which a plugin host makes in a sandbox, so a link a
//! build left in the copy can lead it nowhere it couldn't go anyway.
//!
//! Only what changed since the last copy is copied again, and what a build made in the copy, such
//! as Gradle's `.gradle` and `build` folders, stays, so the next is quick.

use std::{
    collections::HashMap,
    fs::{self, Metadata},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    thread,
    time::UNIX_EPOCH,
};

use anyhow::{Context as _, Result};
use sandbox::own_folder;
use serde::{Deserialize, Serialize};

/// The copy, in the build's folder.
pub(super) const PROJECT: &str = "project";
/// The files the plugin gives a build, in the build's folder.
pub(super) const FILES: &str = "files";
/// Where a build writes what it makes for the plugin, in the build's folder.
const OUT: &str = "out";
/// What was copied when, in the build's folder.
const COPIED: &str = "copied.json";
/// How many files are copied at once.
const AT_ONCE: usize = 8;

/// What a plugin host copies to a build's folder.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Mirror {
    pub worktree: PathBuf,
    /// The files to copy, relative to the worktree.
    pub files: Vec<PathBuf>,
    /// The build's folder.
    pub build: PathBuf,
    /// Files to write in the build's folder, each with its path there.
    pub inputs: Vec<(String, Vec<u8>)>,
}

/// A file's length and when it changed, in nanoseconds.
type Stamp = (u64, u64);

/// The stamps of a file in the worktree, and of its copy.
type Copied = HashMap<PathBuf, (Stamp, Stamp)>;

impl Mirror {
    /// Makes the copy the same as the worktree, and writes the inputs. A file that can't be read,
    /// such as a link to one outside the worktree, isn't copied.
    pub fn copy(&self) -> Result<()> {
        let project = self.build.join(PROJECT);
        own_folder(&project)?;
        // Holds only what this build is given.
        fs::remove_dir_all(self.build.join(FILES)).ok();
        for folder in [FILES, OUT] {
            own_folder(&self.build.join(folder))?;
        }
        for (name, contents) in &self.inputs {
            let at = self.build.join(name);
            fs::write(&at, contents).with_context(|| format!("Couldn't write {}", at.display()))?;
        }

        let record = self.build.join(COPIED);
        let before: Copied = (fs::read(&record).ok())
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        // Until it's done, what's there isn't known.
        fs::remove_file(&record).ok();
        let all = Mutex::new(Copied::new());
        let each = self.files.len().div_ceil(AT_ONCE).max(1);
        let (project, before, copied) = (&project, &before, &all);
        thread::scope(|scope| {
            let copying: Vec<_> = (self.files.chunks(each))
                .map(|files| {
                    scope.spawn(move || -> Result<()> {
                        for file in files {
                            if let Some(stamps) = self.copy_file(file, project, before)? {
                                let mut copied =
                                    copied.lock().unwrap_or_else(PoisonError::into_inner);
                                copied.insert(file.clone(), stamps);
                            }
                        }
                        Ok(())
                    })
                })
                .collect();
            (copying.into_iter())
                .try_for_each(|copying| copying.join().expect("copying doesn't panic"))
        })?;
        let copied = all.into_inner().unwrap_or_else(PoisonError::into_inner);
        for gone in before.keys().filter(|file| !copied.contains_key(*file)) {
            fs::remove_file(project.join(gone)).ok();
            // Gradle takes an empty folder for a project's, or a source folder. One with
            // something in it isn't removed.
            for folder in gone.ancestors().skip(1) {
                if folder.as_os_str().is_empty() || fs::remove_dir(project.join(folder)).is_err() {
                    break;
                }
            }
        }
        fs::write(&record, serde_json::to_vec(&copied)?).context("Couldn't write what was copied")
    }

    /// Copies `file`, unless its copy is as it was last made `before`. Gives its stamps, or
    /// nothing for one that can't be read.
    fn copy_file(
        &self,
        file: &Path,
        project: &Path,
        before: &Copied,
    ) -> Result<Option<(Stamp, Stamp)>> {
        let (from, to) = (self.worktree.join(file), project.join(file));
        let Some(source) = fs::metadata(&from).ok().filter(Metadata::is_file) else {
            return Ok(None);
        };
        let source = stamp(&source);
        let existing = fs::symlink_metadata(&to).ok();
        if let (Some(&stamps), Some(existing)) = (before.get(file), &existing)
            && stamps == (source, stamp(existing))
        {
            return Ok(Some(stamps));
        }
        if let Some(existing) = existing {
            let removed = if existing.is_dir() {
                fs::remove_dir_all(&to)
            } else {
                remove_file(&to, &existing)
            };
            removed.with_context(|| format!("Couldn't replace {}", to.display()))?;
        }
        if let Some(folder) = to.parent()
            && fs::create_dir_all(folder).is_err()
        {
            // Something else is in a folder's place, as when a file became a folder.
            for part in Path::new(file).ancestors().skip(1) {
                let at = project.join(part);
                if fs::symlink_metadata(&at).is_ok_and(|found| !found.is_dir()) {
                    fs::remove_file(&at).ok();
                }
            }
            fs::create_dir_all(folder)
                .with_context(|| format!("Couldn't make {}", folder.display()))?;
        }
        // Such as one Git lists that the sandbox can't read, as it's a link out of the worktree.
        if fs::copy(&from, &to).is_err() {
            fs::remove_file(&to).ok();
            return Ok(None);
        }
        Ok(Some((source, stamp(&fs::symlink_metadata(&to)?))))
    }
}

/// Removes a file, even one marked read-only, which Windows otherwise refuses.
fn remove_file(path: &Path, found: &Metadata) -> std::io::Result<()> {
    if cfg!(windows) && found.permissions().readonly() {
        let mut permissions = found.permissions();
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "only on Windows, where it's an attribute, and the file is removed next"
        )]
        permissions.set_readonly(false);
        fs::set_permissions(path, permissions)?;
    }
    fs::remove_file(path)
}

fn stamp(found: &Metadata) -> Stamp {
    let changed = (found.modified().ok()).and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    let nanos = changed.map_or(0, |at| u64::try_from(at.as_nanos()).unwrap_or(u64::MAX));
    (found.len(), nanos)
}
