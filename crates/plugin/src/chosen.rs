//! What the user chose for a server's options, as the plugin is told it, and the files and folders
//! that lends.
//!
//! The choices are the user's own: they're in the settings files in the config folder, which no
//! repository can change. Where a path leads can still be a repository's to say, when it goes
//! through a link in one, so such a path isn't lent. One in the worktree is only named, as the
//! server sees the worktree already, and Wasmtime keeps it from following links out of there.
//!
//! WASI lends folders, not files, and lending the folder a file is in would show the server what's
//! beside it. So a file is copied, into a folder of its own in the cache, as its server starts.

use std::{
    fs,
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Context as _, Result};
use model::{OptionValue as Given, ServerOptions};
use plugin_protocol::{Chosen, ChosenJdk, ChosenPath, LENT, OptionValue};

use crate::{
    folders::refused,
    install::{self, Held, LOCK_WAIT},
    manifest::{OptionKind, ServerOption},
    wasm::Mount,
};

/// The most links followed to where a path leads.
const MOST_LINKS: usize = 40;

/// What a server is given for its options.
#[derive(Default)]
pub(crate) struct Options {
    pub values: Vec<OptionValue>,
    /// The files and folders lent for them.
    pub mounts: Vec<Mount>,
    /// Keeps the copies of the files lent while the server runs.
    pub held: Vec<Held>,
}

/// Where the files and folders the user chose are looked for.
pub(crate) struct Places<'a> {
    pub worktree: &'a Path,
    pub home: Option<&'a Path>,
    /// Holds the copies made for the worktree, unless there's no cache folder.
    pub copies: Option<&'a Path>,
}

/// Where a path the user chose is.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    /// In the worktree, at this path in it.
    InWorktree(String),
    Folder(PathBuf),
    File(PathBuf),
}

impl Options {
    /// What `chosen` holds for each of `options`, with what that lends.
    pub fn new(options: &[ServerOption], chosen: &ServerOptions, places: &Places<'_>) -> Self {
        let mut made = Self::default();
        for option in options {
            let text = |given: Option<&Given>| match given {
                Some(Given::Text(text)) => text.clone(),
                _ => String::new(),
            };
            let list = |given: Option<&Given>| match given {
                Some(Given::List(list)) => list.clone(),
                _ => Vec::new(),
            };
            let given = chosen.get(&option.key);
            let value = match option.kind {
                OptionKind::Choice => Chosen::Choice(text(given)),
                // It's named once it's known which are lent.
                OptionKind::Jdk => Chosen::Jdk(match text(given) {
                    path if path.is_empty() => ChosenJdk::Any,
                    path => ChosenJdk::Missing(path),
                }),
                OptionKind::Strings => Chosen::Strings(list(given)),
                OptionKind::Paths => Chosen::Paths(
                    (list(given).into_iter())
                        .map(|path| ChosenPath {
                            guest: made.lend(&path, places),
                            path,
                        })
                        .collect(),
                ),
            };
            made.values.push(OptionValue {
                key: option.key.clone(),
                value,
            });
        }
        made
    }

    /// Where the server sees `path`, which it's lent if it's outside the worktree, or a sentence
    /// saying why it isn't.
    fn lend(&mut self, path: &str, places: &Places<'_>) -> Result<String, String> {
        let number = self.mounts.len() + 1;
        let name = || {
            let name = Path::new(path).file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        let (host, mounted, guest) = match find(path, places)? {
            Found::InWorktree(path) => return Ok(format!("/workspace/{path}")),
            Found::Folder(folder) => {
                let guest = format!("{LENT}/{number}/{}", name());
                (folder, guest.clone(), guest)
            }
            Found::File(file) => {
                let (copy, held) = copy(&file, &name(), places.copies).map_err(|error| {
                    format!("Tarkka couldn't copy {path} to lend it: {error:#}.")
                })?;
                self.held.push(held);
                let folder = format!("{LENT}/{number}");
                let guest = format!("{folder}/{}", name());
                (copy, folder, guest)
            }
        };
        self.mounts.push(Mount {
            host,
            guest: mounted,
            writable: false,
        });
        Ok(guest)
    }

    /// Names each JDK chosen as it's lent, given the `jdks` that are, each with its name and path,
    /// and says of each path in `left_out`, where the server would have seen it, that it isn't.
    pub fn started(&mut self, jdks: &[(String, PathBuf)], left_out: &[String]) {
        for option in &mut self.values {
            match &mut option.value {
                Chosen::Jdk(jdk) => {
                    let ChosenJdk::Missing(path) = jdk else {
                        continue;
                    };
                    let lent = jdks.iter().find(|(_, lent)| lent == Path::new(path));
                    if let Some((name, _)) = lent {
                        *jdk = ChosenJdk::Named(name.clone());
                    }
                }
                Chosen::Paths(paths) => {
                    for path in paths {
                        let unreadable = (path.guest.as_ref()).is_ok_and(|guest| {
                            left_out.iter().any(|out| Path::new(guest).starts_with(out))
                        });
                        if unreadable {
                            path.guest = Err(format!(
                                "The plugin's sandbox can't be let read {}, which only an \
                                 administrator may change.",
                                path.path
                            ));
                        }
                    }
                }
                Chosen::Choice(_) | Chosen::Strings(_) => {}
            }
        }
    }
}

/// Where `given` is, or a sentence saying why it isn't lent.
fn find(given: &str, places: &Places<'_>) -> Result<Found, String> {
    let in_home = given
        .strip_prefix("~/")
        .or_else(|| given.strip_prefix("~\\"));
    let path = match (in_home, places.home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(given),
    };
    if !path.is_absolute() {
        return inside(&path).map(Found::InWorktree).ok_or_else(|| {
            format!("{given} isn't a path in the project, nor a whole path on this machine.")
        });
    }
    if let Ok(path) = path.strip_prefix(places.worktree) {
        return inside(path)
            .map(Found::InWorktree)
            .ok_or_else(|| format!("{given} isn't a path in the project."));
    }
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(format!("{given} has a \"..\" in it, so it isn't lent."));
    }
    if passes_repository_link(&path) {
        return Err(format!(
            "{given} goes through a link in a repository, which a pull request could point \
             anywhere, so it isn't lent. Choose where it leads instead."
        ));
    }
    let real = (path.canonicalize()).map_err(|_| format!("There's nothing at {given}."))?;
    if refused(&real, places.home) || real.parent().is_none() {
        return Err(format!(
            "{given} holds the home folder or a whole drive, or is where credentials are kept, so \
             it isn't lent."
        ));
    }
    // As when the worktree is written in another case on Windows.
    if let Ok(worktree) = places.worktree.canonicalize()
        && let Some(path) = real.strip_prefix(&worktree).ok().and_then(inside)
    {
        return Ok(Found::InWorktree(path));
    }
    if real.is_dir() {
        Ok(Found::Folder(path))
    } else if real.is_file() {
        Ok(Found::File(path))
    } else {
        Err(format!("{given} is neither a file nor a folder."))
    }
}

/// `path` as a server sees one in its worktree, unless it leads out of it.
fn inside(path: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for part in path.components() {
        match part {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

/// Whether the way to `path` goes through a link that's in a repository.
fn passes_repository_link(path: &Path) -> bool {
    let mut path = path.to_path_buf();
    for _ in 0..MOST_LINKS {
        // Unix reads a link written with a `/` after it as the folder it leads to, so none is left.
        path = path.components().collect();
        // From the root, as a link changes where what's after it is.
        let folders: Vec<_> = path.ancestors().map(Path::to_path_buf).collect();
        let link = (folders.iter().rev()).find(|part| part.is_symlink());
        let Some(link) = link else {
            return false;
        };
        let in_repository = (link.ancestors().skip(1)).any(|folder| folder.join(".git").exists());
        let (Ok(target), Ok(rest), Some(folder)) =
            (fs::read_link(link), path.strip_prefix(link), link.parent())
        else {
            return true;
        };
        if in_repository {
            return true;
        }
        path = folder.join(target).join(rest);
    }
    true
}

/// Copies `file` into a folder of its own in `copies`, unless it's there from before and hasn't
/// changed since, and returns the folder, which is kept while it's held.
fn copy(file: &Path, name: &str, copies: Option<&Path>) -> Result<(PathBuf, Held)> {
    let copies = copies.context("it has no cache folder")?;
    let metadata = fs::metadata(file)?;
    let changed = (metadata.modified().ok())
        .and_then(|changed| changed.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    let stamp = format!("{} {changed} {}", metadata.len(), file.display());
    let folder = copies.join(&install::hash(stamp.as_bytes())[..16]);
    let held = install::once_held(
        LOCK_WAIT,
        &folder,
        &stamp,
        |folder| folder.join(name).is_file(),
        |whole, _| {
            fs::copy(file, whole.join(name))?;
            Ok(())
        },
    )?;
    Ok((folder, held))
}

#[cfg(test)]
mod tests;
