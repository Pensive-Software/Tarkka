//! Watches a plugin server's worktree, so the server hears which files changed rather than
//! checking them all.

use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::Duration,
};

use anyhow::Result;
use notify::{EventKind, RecursiveMode, Watcher as _};

/// How long the worktree must be still before what changed is sent, so a checkout that changes
/// many files arrives as one call.
const QUIET: Duration = Duration::from_millis(200);

/// More changes than this at once are sent as "anything may have changed", which a server checks
/// as cheaply as it can, rather than as a list too long to be worth sending.
const MOST: usize = 10_000;

/// Watches a worktree until it's dropped.
pub(crate) struct Watch {
    _watcher: notify::RecommendedWatcher,
}

/// Watches `worktree`, telling `changed` the paths in it that changed, relative to it and joined
/// with `/`, once they stop changing, or `None` when it can't tell which, as when the system
/// missed some. Paths in `.git` are left out, as Git's own files aren't the worktree's.
pub(crate) fn watch(
    worktree: &Path,
    changed: impl Fn(Option<Vec<String>>) + Send + 'static,
) -> Result<Watch> {
    let (events, received) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(events)?;
    watcher.watch(worktree, RecursiveMode::Recursive)?;
    // macOS names changes by the folder's real path, without the links in the one given.
    let roots: Vec<PathBuf> = [Some(worktree.to_path_buf()), worktree.canonicalize().ok()]
        .into_iter()
        .flatten()
        .collect();
    thread::Builder::new()
        .name("plugin worktree watcher".into())
        .spawn(move || {
            // Ends once the watcher's dropped, which drops its sender.
            while let Ok(first) = received.recv() {
                let mut paths = Some(BTreeSet::new());
                let mut event = first;
                loop {
                    add(&roots, event, &mut paths);
                    match received.recv_timeout(QUIET) {
                        Ok(next) => event = next,
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                match paths {
                    Some(paths) if paths.is_empty() => {}
                    paths => changed(paths.map(|paths| paths.into_iter().collect())),
                }
            }
        })?;
    Ok(Watch { _watcher: watcher })
}

/// Adds what `event` says changed in the worktree at `roots` to `paths`, or makes it `None` when
/// it can't tell.
fn add(
    roots: &[PathBuf],
    event: notify::Result<notify::Event>,
    paths: &mut Option<BTreeSet<String>>,
) {
    let Ok(event) = event else {
        *paths = None;
        return;
    };
    if event.need_rescan() {
        *paths = None;
    }
    let Some(set) = paths else {
        return;
    };
    // Reading a file, or changing only its times or permissions, changes nothing a server reads.
    if matches!(
        event.kind,
        EventKind::Access(_) | EventKind::Modify(notify::event::ModifyKind::Metadata(_))
    ) {
        return;
    }
    set.extend(
        event
            .paths
            .iter()
            .filter_map(|path| (roots.iter()).find_map(|root| relative(root, path))),
    );
    if set.len() > MOST {
        *paths = None;
    }
}

/// `path` relative to `worktree`, joined with `/`, unless it's outside it, in `.git`, or not
/// UTF-8, which a server couldn't open.
fn relative(worktree: &Path, path: &Path) -> Option<String> {
    let inside = path.strip_prefix(worktree).ok()?;
    let mut parts = Vec::new();
    for component in inside.components() {
        let Component::Normal(part) = component else {
            return None;
        };
        parts.push(part.to_str()?);
    }
    if parts.is_empty() || parts[0] == ".git" {
        return None;
    }
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests;
