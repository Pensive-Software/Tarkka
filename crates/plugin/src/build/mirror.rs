//! The copy of a worktree its builds run in, which a plugin host makes in a sandbox, so a link a
//! build left in the copy can lead it nowhere it couldn't go anyway.
//!
//! The project's own links are a pull request's to make, and could lead to what Git ignores, such
//! as `.env`, or to `.git/config`, which a build mustn't see. So one is copied only as the file it
//! leads to, and only when Git lists that too.
//!
//! Only what changed since the last copy is copied again, and what a build made in the copy, such
//! as Gradle's `.gradle` and `build` folders, stays, so the next is quick.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, Metadata},
    path::{Component, Path, PathBuf},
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
/// How many links to links are followed.
const MAX_LINKS: usize = 8;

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
    /// Makes the copy the same as the worktree, and writes the inputs. A file that can't be read
    /// isn't copied, nor is a link to one that isn't among `files`.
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
            if let Some(folder) = at.parent() {
                fs::create_dir_all(folder)
                    .with_context(|| format!("Couldn't make {}", folder.display()))?;
            }
            fs::write(&at, contents).with_context(|| format!("Couldn't write {}", at.display()))?;
        }

        let record = self.build.join(COPIED);
        let before: Copied = (fs::read(&record).ok())
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        // Until it's done, what's there isn't known.
        fs::remove_file(&record).ok();
        let listed: HashSet<&Path> = self.files.iter().map(PathBuf::as_path).collect();
        // Before anything is copied, as one renamed only in case is the same file on some systems.
        for gone in before.keys().filter(|file| !listed.contains(&***file)) {
            remove_gone(project.as_path(), gone);
        }
        let all = Mutex::new(Copied::new());
        let each = self.files.len().div_ceil(AT_ONCE).max(1);
        let (project, before, copied, listed) = (&project, &before, &all, &listed);
        thread::scope(|scope| {
            let copying: Vec<_> = (self.files.chunks(each))
                .map(|files| {
                    scope.spawn(move || -> Result<()> {
                        let mut source = Source::new(&self.worktree, listed);
                        for file in files {
                            let Some(from) = source.of(file) else {
                                continue;
                            };
                            if let Some(stamps) = self.copy_file(&from, file, project, before)? {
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
        for unread in before.keys().filter(|file| listed.contains(&***file)) {
            if !copied.contains_key(unread) {
                remove_gone(project, unread);
            }
        }
        fs::write(&record, serde_json::to_vec(&copied)?).context("Couldn't write what was copied")
    }

    /// Copies `file`, which is at `from` in the worktree and no link, unless its copy is as it was
    /// last made `before`. Gives its stamps, or nothing for one that can't be read.
    fn copy_file(
        &self,
        from: &Path,
        file: &Path,
        project: &Path,
        before: &Copied,
    ) -> Result<Option<(Stamp, Stamp)>> {
        let (from, to) = (self.worktree.join(from), project.join(file));
        let Some(source) = (fs::symlink_metadata(&from).ok()).filter(Metadata::is_file) else {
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
                // A link to a folder is removed as a folder on Windows.
                remove_file(&to, &existing).or_else(|error| fs::remove_dir(&to).map_err(|_| error))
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
                    fs::remove_file(&at).or_else(|_| fs::remove_dir(&at)).ok();
                }
            }
            fs::create_dir_all(folder)
                .with_context(|| format!("Couldn't make {}", folder.display()))?;
        }
        // Such as one the user can't read.
        if fs::copy(&from, &to).is_err() {
            fs::remove_file(&to).ok();
            return Ok(None);
        }
        Ok(Some((source, stamp(&fs::symlink_metadata(&to)?))))
    }
}

/// Where the files Git lists in a worktree are, through the project's links.
struct Source<'a> {
    worktree: &'a Path,
    listed: &'a HashSet<&'a Path>,
    /// Whether each folder looked at is, or is in, a link.
    linked: HashMap<PathBuf, bool>,
}

impl<'a> Source<'a> {
    fn new(worktree: &'a Path, listed: &'a HashSet<&'a Path>) -> Self {
        Self {
            worktree,
            listed,
            linked: HashMap::new(),
        }
    }

    /// The path in the worktree of what to copy as `file`: its own, or for a link, that of the
    /// file it leads to, if Git lists that. `None` for one that leads anywhere else.
    fn of(&mut self, file: &Path) -> Option<PathBuf> {
        let mut at = file.to_path_buf();
        for _ in 0..MAX_LINKS {
            // What Git lists isn't in a link, unless that was put there since.
            if self.in_link(at.parent()?) || !self.listed.contains(&*at) {
                return None;
            }
            if !is_link(&self.worktree.join(&at)) {
                return Some(at);
            }
            let target = fs::read_link(self.worktree.join(&at)).ok()?;
            at = joined(at.parent()?, &target)?;
        }
        None
    }

    /// Whether `folder`, or one it's in, is a link.
    fn in_link(&mut self, folder: &Path) -> bool {
        let Some(parent) = folder.parent() else {
            return false;
        };
        if let Some(&linked) = self.linked.get(folder) {
            return linked;
        }
        let linked = self.in_link(parent) || is_link(&self.worktree.join(folder));
        self.linked.insert(folder.to_path_buf(), linked);
        linked
    }
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
}

/// Where `target`, which a link in `folder` holds, leads, relative to the worktree as `folder` is.
/// `None` for one that leads out of it, or isn't relative.
fn joined(folder: &Path, target: &Path) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    for part in target.components() {
        match part {
            Component::Normal(name) => at.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !at.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(at)
}

/// Removes the copy of `file` from `project`, and the folders that leaves empty, as Gradle takes
/// an empty folder for a project's, or a source folder.
fn remove_gone(project: &Path, file: &Path) {
    fs::remove_file(project.join(file)).ok();
    for folder in file.ancestors().skip(1) {
        // One with something in it isn't removed.
        if folder.as_os_str().is_empty() || fs::remove_dir(project.join(folder)).is_err() {
            break;
        }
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
