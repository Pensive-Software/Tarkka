//! Plugins: folders in Tarkka's config folder, each with a `plugin.toml` saying what it adds, and
//! a WebAssembly module that does it, which Tarkka calls through the `plugin-protocol` crate.
//!
//! A plugin runs in a sandbox, in a process of its own. Its module sees only the folders a
//! [`Sandbox`] lends it,
//! read-only unless it says otherwise. It can't run programs, open sockets or read the
//! environment, so a plugin can't reach past what it was given.

mod files;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
mod folders;
mod language;
mod manifest;
mod process;
mod wasm;
mod watch;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};

pub use language::{DATA, PluginServers, SANDBOX};
pub use manifest::{
    Choice, FolderKind, FolderRequest, Group, LanguageServer, Manifest, ServerOption,
};
pub use process::{HOST_FLAG, HostCommand, run_host};
pub use wasm::{Mount, Sandbox};

/// The file in a plugin's folder that declares it.
pub const MANIFEST: &str = "plugin.toml";

/// The version of the plugin protocol this Tarkka speaks, which a plugin must be built with.
pub const PROTOCOL: u32 = plugin_protocol::VERSION;

/// An installed plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    /// The folder it's installed in, which holds its manifest and modules.
    pub folder: PathBuf,
    pub manifest: Manifest,
}

impl Plugin {
    /// Reads the plugin installed in `folder`.
    pub fn load(folder: &Path) -> Result<Self> {
        let path = folder.join(MANIFEST);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("Couldn't read {}", path.display()))?;
        let manifest =
            Manifest::parse(&text).with_context(|| format!("{} isn't valid", path.display()))?;
        Ok(Self {
            folder: folder.to_path_buf(),
            manifest,
        })
    }

    /// Where `server`'s module is.
    pub fn module(&self, server: &LanguageServer) -> PathBuf {
        self.folder.join(&server.module)
    }
}

/// What [`discover`] found.
#[derive(Debug, Default)]
pub struct Discovered {
    /// In the order of their folders' names, the first of any that share an ID.
    pub plugins: Vec<Plugin>,
    /// Why each plugin that couldn't be used was left out.
    pub problems: Vec<anyhow::Error>,
}

/// The plugins installed in `folder`: each folder in it that holds a [`MANIFEST`]. A missing
/// `folder` has none.
pub fn discover(folder: &Path) -> Discovered {
    let mut found = Discovered::default();
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return found,
        Err(error) => {
            found.problems.push(
                anyhow::Error::new(error)
                    .context(format!("Couldn't list the plugins in {}", folder.display())),
            );
            return found;
        }
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.join(MANIFEST).is_file())
        .collect();
    folders.sort();
    for folder in folders {
        match Plugin::load(&folder) {
            Ok(plugin) => {
                if found
                    .plugins
                    .iter()
                    .any(|other| other.manifest.id == plugin.manifest.id)
                {
                    found.problems.push(anyhow::anyhow!(
                        "{} is left out, as another plugin is called {} too",
                        folder.display(),
                        plugin.manifest.id
                    ));
                } else {
                    found.plugins.push(plugin);
                }
            }
            Err(error) => found.problems.push(error),
        }
    }
    found
}

#[cfg(test)]
mod tests;
