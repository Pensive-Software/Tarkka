//! Where things for plugins and servers are kept in Tarkka's cache folder. All of it can be made
//! again when it's lost.

use std::path::{Path, PathBuf};

/// The `/data` of the plugin whose `Plugin::key` is `key`, which its servers in
/// every worktree share. The key of one the user installed is its ID.
pub fn data(cache: &Path, key: &str) -> PathBuf {
    cache.join("plugins").join("data").join(key)
}

/// Holds the `/worktree-data` of the plugin whose key is `key`, a folder for each worktree with a
/// record beside it, as [`sandbox::folders`] keeps them.
pub(crate) fn worktree_data(cache: &Path, key: &str) -> PathBuf {
    cache.join("plugins").join("worktree-data").join(key)
}

/// Holds copies of the files outside the worktree that the user lends the plugin whose key is `key`,
/// kept as [`worktree_data`] is.
pub(crate) fn lent(cache: &Path, key: &str) -> PathBuf {
    cache.join("plugins").join("lent").join(key)
}

/// The compiled modules of the plugin whose key is `key`. Each plugin has its own, as its host may
/// change them.
pub(crate) fn modules(cache: &Path, key: &str) -> PathBuf {
    cache.join("plugins").join("modules").join(key)
}

/// The builds run for the plugin whose key is `key`, which they may change what's in.
pub(crate) fn builds(cache: &Path, key: &str) -> PathBuf {
    cache.join("plugins").join("builds").join(key)
}

/// Holds each plugin the user installed as a zip, unpacked in a folder named by its hash.
pub(crate) fn unpacked(cache: &Path) -> PathBuf {
    cache.join("plugins").join("unpacked")
}

/// Holds a folder for each plugin that comes with Tarkka, with each version in a folder in that,
/// named by its hash.
pub(crate) fn bundled(cache: &Path) -> PathBuf {
    cache.join("bundledplugins")
}

/// Holds the servers Tarkka installs that aren't WebAssembly.
pub fn servers(cache: &Path) -> PathBuf {
    cache.join("language-servers")
}

/// What Tarkka set up for sandboxes, given the folder [`servers`] names.
pub fn sandbox(servers: &Path) -> PathBuf {
    servers.join("sandbox")
}
