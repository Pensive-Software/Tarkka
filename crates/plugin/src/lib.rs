//! Plugins: folders in Tarkka's config folder, each with a `plugin.toml` saying what it adds, and
//! a WebAssembly component that does it, built against the `plugin` world in `wit/plugin.wit`.
//!
//! A plugin runs in a sandbox. Its component sees only the folders a [`Sandbox`] lends it,
//! read-only unless it says otherwise. It can't run programs, open sockets or read the
//! environment, so a plugin can't reach past what it was given.

#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
mod language;
mod manifest;
mod runtime;

/// The host's side of `wit/plugin.wit`.
mod bindings {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "plugin",
    });
}

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};

pub use language::{DATA, PluginServers};
pub use manifest::{Choice, Group, LanguageServer, Manifest, ServerOption};
pub use runtime::{Mount, Runtime, Sandbox};

/// The file in a plugin's folder that declares it.
pub const MANIFEST: &str = "plugin.toml";

/// The API plugins are built against, as WIT, for tools that check they agree with this build.
pub const WIT: &str = include_str!("../wit/plugin.wit");

/// An installed plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    /// The folder it's installed in, which holds its manifest and components.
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

    /// Where `server`'s component is.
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
mod tests {
    use super::*;

    fn install(root: &Path, folder: &str, id: &str) {
        let folder = root.join(folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join(MANIFEST),
            format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\n"),
        )
        .unwrap();
    }

    #[test]
    fn plugins_are_found_by_their_manifests() {
        let root = tempfile::tempdir().unwrap();
        install(root.path(), "b", "beta");
        install(root.path(), "a", "alpha");
        fs::create_dir(root.path().join("not-a-plugin")).unwrap();
        let found = discover(root.path());
        let ids: Vec<_> = found
            .plugins
            .iter()
            .map(|p| p.manifest.id.as_str())
            .collect();
        assert_eq!(ids, ["alpha", "beta"]);
        assert!(found.problems.is_empty(), "{:?}", found.problems);
    }

    #[test]
    fn a_broken_or_repeated_plugin_is_left_out_with_why() {
        let root = tempfile::tempdir().unwrap();
        install(root.path(), "a", "alpha");
        install(root.path(), "b", "alpha");
        fs::create_dir(root.path().join("c")).unwrap();
        fs::write(root.path().join("c").join(MANIFEST), "id = 3").unwrap();
        let found = discover(root.path());
        assert_eq!(found.plugins.len(), 1);
        assert_eq!(found.problems.len(), 2, "{:?}", found.problems);
    }

    #[test]
    fn no_folder_is_no_plugins() {
        let root = tempfile::tempdir().unwrap();
        let found = discover(&root.path().join("missing"));
        assert!(found.plugins.is_empty() && found.problems.is_empty());
    }
}
