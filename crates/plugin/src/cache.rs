//! Where things for plugins and servers are kept in Tarkka's cache folder. All of it can be made
//! again when it's lost.

use std::path::{Path, PathBuf};

/// Holds what plugins' servers and builds keep. Those in no sandbox have a folder of their own, as
/// they run what's kept there, such as compiled modules and Gradle's scripts, which a pull
/// request's code in a sandbox could have changed to reach what it can't itself.
pub(crate) fn plugins(cache: &Path, sandboxed: bool) -> PathBuf {
    let plugins = cache.join("plugins");
    if sandboxed {
        plugins
    } else {
        plugins.join("unsandboxed")
    }
}

/// The `/data` of the plugin whose `Plugin::key` is `key`, in the folder [`plugins`] names, which
/// its servers in every worktree share. The key of one the user installed is its ID.
pub(crate) fn data(plugins: &Path, key: &str) -> PathBuf {
    plugins.join("data").join(key)
}

/// Holds the `/worktree-data` of the plugin whose key is `key`, a folder for each worktree with a
/// record beside it, as [`sandbox::folders`] keeps them.
pub(crate) fn worktree_data(plugins: &Path, key: &str) -> PathBuf {
    plugins.join("worktree-data").join(key)
}

/// Holds copies of the files outside the worktree that the user lends the plugin whose key is `key`,
/// kept as [`worktree_data`] is.
pub(crate) fn lent(plugins: &Path, key: &str) -> PathBuf {
    plugins.join("lent").join(key)
}

/// The compiled modules of the plugin whose key is `key`. Each plugin has its own, as its host may
/// change them.
pub(crate) fn modules(plugins: &Path, key: &str) -> PathBuf {
    plugins.join("modules").join(key)
}

/// The builds run for the plugin whose key is `key`, which they may change what's in.
pub(crate) fn builds(plugins: &Path, key: &str) -> PathBuf {
    plugins.join("builds").join(key)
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
