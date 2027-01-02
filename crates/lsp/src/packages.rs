//! Lets tsgo find, for a pull request's files, the packages installed in the user's worktree.
//!
//! Nothing installs packages for a pull request: installing runs code it can change, and takes
//! minutes. But most change none, so those the user installed are what it needs. When each of its
//! `package.json`s asks for the same packages as the worktree's, and each lockfile is the same,
//! every `node_modules` of the worktree gets one beside the pull request's files, with a link to
//! each package in it. Otherwise it gets none, and the problems tsgo finds aren't shown, as most
//! would only say that a package is missing.
//!
//! A package can be the repository's own, as in a monorepo, which its link then leads to in the
//! pull request's files rather than in the worktree. One the worktree has built but the pull
//! request's files can't have, as Git ignores what's built, would be missing too, so its problems
//! aren't shown either.
//!
//! The links are in the folder Git writes, which must never follow one to the user's packages.
//! [`disk::remove_links`] says how they're removed first.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::Result;
use sandbox::{folders::read_file_itself, link_folder};
use serde_json::Value;

const MANIFEST: &str = "package.json";
const MODULES: &str = "node_modules";

/// What says which version of each package is installed.
const LOCKFILES: [&str; 8] = [
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "bun.lock",
    "bun.lockb",
    "deno.lock",
];

/// What a `package.json` lists the packages to install in.
const DEPENDENCIES: [&str; 2] = ["dependencies", "devDependencies"];

/// What else in a `package.json` changes which packages are installed, or where.
const CHOICES: [&str; 6] = [
    "peerDependencies",
    "optionalDependencies",
    "overrides",
    "resolutions",
    "pnpm",
    "workspaces",
];

/// What in a `package.json` names the files others import it by.
const ENTRIES: [&str; 5] = ["types", "typings", "main", "module", "exports"];

/// The packages a pull request's files were given.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Packages {
    /// The folders they're really in.
    pub(crate) folders: Vec<PathBuf>,
    /// Whether tsgo finds in the pull request's files what it does in the worktree, so its problems
    /// are the pull request's.
    pub(crate) all_found: bool,
}

/// Links the packages installed in `worktree` beside the pull request's files in `files`, in place
/// of any linked before.
pub(crate) fn link(files: &Path, worktree: &Path) -> Result<Packages> {
    disk::remove_links(files)?;
    let Some(manifests) = same_manifests(files, worktree) else {
        return Ok(Packages::default());
    };
    let mut linking = Linking {
        files,
        made: Vec::new(),
        links: BTreeMap::new(),
        folders: BTreeSet::new(),
        all_found: true,
    };
    for folder in manifests.keys() {
        linking.add(folder, &worktree.join(folder).join(MODULES));
    }
    let needs_any = (manifests.values()).any(|manifest| {
        let listed = |key: &str| manifest[key].as_object().is_some_and(|it| !it.is_empty());
        DEPENDENCIES.into_iter().any(listed)
    });
    let all_found = linking.all_found && (!needs_any || !linking.links.is_empty());
    let listed: Vec<_> = (linking.made.iter().chain(linking.links.keys()))
        .cloned()
        .collect();
    if !listed.is_empty() {
        disk::list_links(files, &listed)?;
    }
    for (link, target) in &linking.links {
        link_folder(&files.join(link), target)?;
    }
    Ok(Packages {
        folders: linking.folders.into_iter().collect(),
        all_found,
    })
}

/// Each `package.json` in `files`, by the folder it's in, if all ask for the packages those in
/// `worktree` do.
fn same_manifests(files: &Path, worktree: &Path) -> Option<BTreeMap<PathBuf, Value>> {
    let mut manifests = BTreeMap::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(files.join(&folder)).ok()?.flatten() {
            let name = entry.file_name();
            let path = folder.join(&name);
            // Not through a link, which a pull request could lead anywhere.
            if entry.file_type().ok()?.is_dir() {
                if name != MODULES {
                    folders.push(path);
                }
                continue;
            }
            let Some(name) = name.to_str() else { continue };
            let read = |root: &Path| read_file_itself(&root.join(&path));
            if name == MANIFEST {
                let manifest = parse(&read(files)?)?;
                // One the worktree doesn't have asks for nothing there.
                let theirs = match read(worktree) {
                    Some(text) => parse(&text)?,
                    None => Value::Null,
                };
                let mut keys = DEPENDENCIES.iter().chain(&CHOICES);
                if keys.any(|key| manifest[key] != theirs[key]) {
                    return None;
                }
                manifests.insert(folder.clone(), manifest);
            } else if LOCKFILES.contains(&name) && lines(read(files)?) != lines(read(worktree)?) {
                return None;
            }
        }
    }
    Some(manifests)
}

fn parse(manifest: &[u8]) -> Option<Value> {
    // Some editors begin one with a byte order mark.
    let text = manifest.strip_prefix(b"\xef\xbb\xbf").unwrap_or(manifest);
    serde_json::from_slice(text).ok()
}

/// `text` with every line ending as Git keeps it, as it may write others in the worktree.
fn lines(mut text: Vec<u8>) -> Vec<u8> {
    text.retain(|&byte| byte != b'\r');
    text
}

/// What's to be linked.
struct Linking<'a> {
    files: &'a Path,
    /// The folders to make for the links, each after the one it's in.
    made: Vec<PathBuf>,
    /// Where each link leads, by its path in `files`.
    links: BTreeMap<PathBuf, PathBuf>,
    folders: BTreeSet<PathBuf>,
    all_found: bool,
}

impl Linking<'_> {
    /// Adds what's installed in `modules`, a `node_modules` of the worktree's, if it's there, for
    /// the one in `folder` in the pull request's files.
    fn add(&mut self, folder: &Path, modules: &Path) {
        let Ok(modules) = modules.canonicalize() else {
            return;
        };
        let beside = folder.join(MODULES);
        // The pull request's own.
        if fs::symlink_metadata(self.files.join(&beside)).is_ok() {
            return;
        }
        // A `node_modules` can be a link to another worktree's, whose packages are then its own.
        let root = (modules.ancestors().nth(folder.components().count() + 1))
            .unwrap_or(&modules)
            .to_path_buf();
        self.made.push(beside.clone());
        self.add_each(&modules, &beside, &modules, &root);
        self.folders.insert(plain(&modules));
    }

    /// Adds each package in `from`, which is `modules` or a scope's folder in it, such as `@types`,
    /// to `to`. `root` is the worktree `modules` is in.
    fn add_each(&mut self, from: &Path, to: &Path, modules: &Path, root: &Path) {
        for entry in fs::read_dir(from).into_iter().flatten().flatten() {
            let (Ok(kind), name) = (entry.file_type(), entry.file_name()) else {
                continue;
            };
            // Such as `.bin`, which nothing imports.
            if kind.is_file() || name.to_string_lossy().starts_with('.') {
                continue;
            }
            let link = to.join(&name);
            if kind.is_dir() && from == modules && name.to_string_lossy().starts_with('@') {
                self.made.push(link.clone());
                self.add_each(&entry.path(), &link, modules, root);
                continue;
            }
            // One whose link leads nowhere is missing in the worktree too.
            let Ok(package) = entry.path().canonicalize() else {
                continue;
            };
            if package.starts_with(modules) {
                self.links.insert(link, plain(&package));
                continue;
            }
            let Ok(inside) = package.strip_prefix(root) else {
                // Linked from a folder of the user's that says nothing of what else it needs.
                self.all_found = false;
                continue;
            };
            match up_to_modules(inside) {
                // pnpm keeps each in the workspace's `node_modules`.
                Some(installed) => {
                    self.folders.insert(plain(&root.join(installed)));
                    self.links.insert(link, plain(&package));
                }
                None => self.add_own(link, inside, &package),
            }
        }
    }

    /// Adds a `link` to the repository's own package in `folder`, which the worktree has at
    /// `package`.
    fn add_own(&mut self, link: PathBuf, folder: &Path, package: &Path) {
        let own = self.files.join(folder);
        // One it removes is missing for what still imports it, as it would be for its author.
        if !is_folder_itself(self.files, folder) {
            return;
        }
        let manifest = read_file_itself(&own.join(MANIFEST)).and_then(|text| parse(&text));
        let mut entries = Vec::new();
        for key in ENTRIES {
            paths_in(
                &manifest.as_ref().unwrap_or(&Value::Null)[key],
                &mut entries,
            );
        }
        let has_one = |root: &Path| entries.iter().any(|entry| root.join(entry).exists());
        if has_one(package) && !has_one(&own) {
            self.all_found = false;
        }
        self.links.insert(link, own);
    }
}

/// `path` up to its first `node_modules`, if it's in one.
fn up_to_modules(path: &Path) -> Option<PathBuf> {
    let parts: Vec<_> = path.components().collect();
    let at = parts.iter().position(|part| part.as_os_str() == MODULES)?;
    Some(parts[..=at].iter().collect())
}

/// Whether `path` in `root` is a folder that no link leads to.
fn is_folder_itself(root: &Path, path: &Path) -> bool {
    let mut at = root.to_path_buf();
    path.components().all(|part| {
        at.push(part);
        fs::symlink_metadata(&at).is_ok_and(|found| found.is_dir())
    })
}

/// Adds the paths in a package that `value`, one of its [`ENTRIES`], names.
fn paths_in(value: &Value, paths: &mut Vec<PathBuf>) {
    match value {
        // One with a `*` stands for several.
        Value::String(path) if !path.contains('*') => {
            let path = Path::new(path.trim_start_matches("./"));
            if (path.components()).all(|part| matches!(part, Component::Normal(_))) {
                paths.push(path.to_path_buf());
            }
        }
        Value::Object(conditions) => {
            (conditions.values()).for_each(|value| paths_in(value, paths));
        }
        Value::Array(choices) => choices.iter().for_each(|value| paths_in(value, paths)),
        _ => {}
    }
}

/// `path`, which Windows gave as `\\?\C:\`, as it's usually written.
fn plain(path: &Path) -> PathBuf {
    let text = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"));
    match text {
        Some(text) if !text.starts_with("UNC") => text.into(),
        _ => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests;
