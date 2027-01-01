//! Plugins: zips in Tarkka's config folder, each with a `plugin.toml` saying what it adds, and
//! a WebAssembly module that does it, which Tarkka calls through the `plugin-protocol` crate. Some
//! come with Tarkka instead. See [`bundled`].
//!
//! A plugin runs in a sandbox, in a process of its own. Its module sees only the folders a
//! [`Sandbox`] lends it,
//! read-only unless it says otherwise. It can't run programs, open sockets or read the
//! environment, so a plugin can't reach past what it was given.

mod archive;
mod build;
pub mod bundled;
pub mod cache;
mod chosen;
mod download;
mod files;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
mod folders;
pub mod install;
mod language;
mod manifest;
mod process;
mod wasm;
mod watch;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use install::{Held, LOCK_WAIT, named_by_hash, once_held, prune};
use sha2::{Digest as _, Sha256};

pub use build::ListFiles;
pub use download::{Fetch, Https};
pub use language::PluginServers;
pub use manifest::{
    Choice, FolderKind, FolderRequest, Group, LanguageServer, Manifest, OptionKind, PermissionKind,
    PermissionRequest, ServerOption,
};
pub use process::{HOST_FLAG, HostCommand, run_host};
pub use wasm::{Mount, Sandbox};
pub use watch::{Watch, watch};

/// The file in a plugin's folder that declares it.
pub const MANIFEST: &str = "plugin.toml";

/// The version of the plugin protocol this Tarkka speaks, which a plugin must be built with.
pub const PROTOCOL: u32 = plugin_protocol::VERSION;

/// An installed plugin.
#[derive(Clone, Debug)]
pub struct Plugin {
    /// The folder its manifest and modules are in.
    pub folder: PathBuf,
    pub manifest: Manifest,
    /// Changes whenever any of its files do, so a server knows when it's running an old one.
    pub revision: String,
    /// A hash of its manifest and every file with it, which the user's trust in it is for, so another
    /// plugin installed later with the same ID, or a changed one, isn't trusted for it.
    pub fingerprint: String,
    /// Whether it's one that comes with Tarkka, matching its pin. What it asks for is accepted
    /// without asking the user. A copy of one in the plugins folder isn't, whatever its ID.
    pub bundled: bool,
    /// Keeps `folder` while it's in use, when that's one Tarkka unpacked.
    held: Option<Held>,
}

impl Plugin {
    /// Reads the plugin in `folder`.
    pub fn load(folder: &Path) -> Result<Self> {
        let path = folder.join(MANIFEST);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("Couldn't read {}", path.display()))?;
        let manifest =
            Manifest::parse(&text).with_context(|| format!("{} isn't valid", path.display()))?;
        let fingerprint = fingerprint(folder, &text);
        Ok(Self {
            folder: folder.to_path_buf(),
            manifest,
            fingerprint,
            revision: String::new(),
            bundled: false,
            held: None,
        })
    }

    /// Unpacks the plugin in the zip at `path` into a folder in `unpacked`, unless it's there.
    fn load_zip(path: &Path, unpacked: Option<&Path>) -> Result<Self> {
        let unpacked = unpacked.context(
            "there's no folder to unpack it in. Set cache.folder in settings.toml to choose one",
        )?;
        let hash = install::sha256(path)?;
        let folder = named_by_hash(unpacked, &hash);
        let held = once_held(LOCK_WAIT, &folder, &hash, is_whole, |whole, work| {
            // A copy, as a build can replace the zip at any moment, and what's kept under a hash
            // has to be what has it.
            let zip = work.join("zip");
            fs::copy(path, &zip)?;
            if install::sha256(&zip)? != hash {
                bail!("it changed while Tarkka read it");
            }
            archive::unpack(&zip, whole)?;
            check_whole(whole)
        })?;
        let mut plugin = Self::load(&folder)?;
        plugin.held(hash, held);
        Ok(plugin)
    }

    /// Says it's in a folder Tarkka unpacked, from the zip with the hash `revision`.
    fn held(&mut self, revision: String, held: Held) {
        self.revision = revision;
        self.held = Some(held);
    }

    /// What its data, its compiled modules and its sandbox are named by. A plugin that comes with
    /// Tarkka shares none of them with a copy the user runs instead, which it would otherwise
    /// trust. An ID has no dots, so no other plugin's is the same.
    pub(crate) fn key(&self) -> String {
        let id = &self.manifest.id;
        if self.bundled {
            format!("bundled.{id}")
        } else {
            id.clone()
        }
    }

    /// Where `server`'s module is.
    pub fn module(&self, server: &LanguageServer) -> PathBuf {
        self.folder.join(&server.module)
    }
}

/// Fails unless the plugin unpacked in `folder` has a manifest and the modules that names.
fn check_whole(folder: &Path) -> Result<()> {
    let text =
        fs::read_to_string(folder.join(MANIFEST)).context("it has no plugin.toml at its root")?;
    let manifest = Manifest::parse(&text).context("its plugin.toml isn't valid")?;
    for server in &manifest.language_servers {
        if !folder.join(&server.module).is_file() {
            bail!(
                "it has no {}, which its plugin.toml names",
                server.module.display()
            );
        }
    }
    Ok(())
}

fn is_whole(folder: &Path) -> bool {
    check_whole(folder).is_ok()
}

/// A hash of the manifest's `text` and of every file in `folder`, as hex. A module does what the
/// files beside it say, such as a script it has a build run.
fn fingerprint(folder: &Path, text: &str) -> String {
    let mut hash = Sha256::new();
    let mut add = |bytes: &[u8]| {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    add(text.as_bytes());
    for (path, _) in files_in(folder) {
        let name = path.strip_prefix(folder).unwrap_or(&path);
        add(name.as_os_str().as_encoded_bytes());
        // One that can't be read is hashed as nothing, as the plugin can't read it either.
        add(install::sha256(&path).unwrap_or_default().as_bytes());
    }
    hash.finalize()[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What [`discover`] found.
#[derive(Debug, Default)]
pub struct Discovered {
    /// In the order of their files' names, the first of any that share an ID.
    pub plugins: Vec<Plugin>,
    /// Why each plugin that couldn't be used was left out.
    pub problems: Vec<anyhow::Error>,
}

/// The plugins installed in `folder`: each zip in it, and each folder in it that holds a
/// [`MANIFEST`], as a plugin being written is. A missing `folder` has none. Zips are unpacked in
/// the folder `cache`, where those of plugins no longer installed are removed.
pub fn discover(folder: &Path, cache: Option<&Path>) -> Discovered {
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
    let mut paths: Vec<PathBuf> = (entries.flatten())
        // One still being put there is called that.
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    let unpacked = cache.map(cache::unpacked);
    for path in paths {
        let is_zip = path
            .extension()
            .is_some_and(|it| it.eq_ignore_ascii_case("zip"));
        let plugin = if path.join(MANIFEST).is_file() {
            Plugin::load(&path).map(|plugin| Plugin {
                revision: revision(&path),
                ..plugin
            })
        } else if is_zip && path.is_file() {
            Plugin::load_zip(&path, unpacked.as_deref())
                .with_context(|| format!("Couldn't use {}", path.display()))
        } else {
            continue;
        };
        match plugin {
            Ok(plugin)
                if (found.plugins.iter()).any(|other| other.manifest.id == plugin.manifest.id) =>
            {
                found.problems.push(anyhow::anyhow!(
                    "{} is left out, as another plugin is called {} too",
                    path.display(),
                    plugin.manifest.id
                ));
            }
            Ok(plugin) => found.plugins.push(plugin),
            Err(error) => found.problems.push(error),
        }
    }
    if let Some(unpacked) = unpacked {
        let used: Vec<_> = (found.plugins.iter())
            .map(|plugin| plugin.folder.clone())
            .collect();
        prune(&unpacked, &used);
    }
    found
}

/// Changes when any file in `folder` does, going by their sizes and times, so nothing large is
/// read each time.
fn revision(folder: &Path) -> String {
    let files: Vec<_> = (files_in(folder).into_iter())
        .map(|(path, found)| (path, found.len(), found.modified().ok()))
        .collect();
    format!("{:x}", Sha256::digest(format!("{files:?}")))
}

/// Every file in `folder`, and in the folders in it, sorted by path.
fn files_in(folder: &Path) -> Vec<(PathBuf, fs::Metadata)> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            // Not following links, which could go round in circles.
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            if metadata.is_dir() {
                folders.push(entry.path());
            } else {
                files.push((entry.path(), metadata));
            }
        }
    }
    files.sort_by(|(a, _), (b, _)| a.cmp(b));
    files
}

#[cfg(test)]
mod tests;
