//! Watches a plugin server's worktree, so the server hears which files changed rather than
//! checking them all, and the folder plugins are installed in.

use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use notify::{EventKind, RecursiveMode, Watcher as _};

/// How long the worktree must be still before what changed is sent, so a checkout that changes
/// many files arrives as one call.
const QUIET: Duration = Duration::from_millis(200);

/// The longest what changed waits to be sent, however busy the worktree is, as when a program
/// writes its log in it all the time.
const LONGEST: Duration = Duration::from_secs(2);

/// The longest when it can't tell what changed, as during a large build, where sending sooner
/// would only have the server check everything again and again.
const LONGEST_UNKNOWN: Duration = Duration::from_secs(30);

/// More changes than this at once are sent as "anything may have changed", which a server checks
/// as cheaply as it can, rather than as a list too long to be worth sending.
const MOST: usize = 10_000;

/// Watches a worktree until it's dropped.
#[must_use]
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
}

/// Watches `worktree`, telling `changed` the paths in it that changed, relative to it and joined
/// with `/`, once they stop changing, or `None` when it can't tell which, as when the system
/// missed some. Paths in `.git` are left out, as Git's own files aren't the worktree's.
pub fn watch(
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
                let started = Instant::now();
                let mut still_from = started;
                let mut event = first;
                loop {
                    // Only what a server would hear about keeps it waiting.
                    if add(&roots, event, &mut paths) {
                        still_from = Instant::now();
                    }
                    let longest = if paths.is_some() {
                        LONGEST
                    } else {
                        LONGEST_UNKNOWN
                    };
                    let until = (still_from + QUIET).min(started + longest);
                    match received.recv_timeout(until.saturating_duration_since(Instant::now())) {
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
/// it can't tell. Says whether it was anything a server would hear about.
fn add(
    roots: &[PathBuf],
    event: notify::Result<notify::Event>,
    paths: &mut Option<BTreeSet<String>>,
) -> bool {
    let Ok(event) = event else {
        *paths = None;
        return true;
    };
    if event.need_rescan() {
        *paths = None;
        return true;
    }
    // Reading a file, or changing only its times or permissions, changes nothing a server reads.
    if matches!(
        event.kind,
        EventKind::Access(_) | EventKind::Modify(notify::event::ModifyKind::Metadata(_))
    ) {
        return false;
    }
    let mut changed = (event.paths.iter())
        .filter_map(|path| (roots.iter()).find_map(|root| relative(root, path)))
        .peekable();
    if changed.peek().is_none() {
        return false;
    }
    let Some(set) = paths else {
        return true;
    };
    set.extend(changed);
    if set.len() > MOST {
        *paths = None;
    }
    true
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
