//! What a project's `package.json` offers to run: its scripts, each as a run configuration that
//! goes through the package manager the project uses.

use std::path::Path;

use anyhow::Result;
use indexmap::IndexMap;
use serde::{Deserialize, de::IgnoredAny};

use crate::{GitBackend, RunConfig, RunKind, Version};

/// Where a project lists its scripts, relative to its root.
pub const PACKAGE_FILE: &str = "package.json";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PackageFile {
    #[default]
    Missing,
    /// It isn't valid JSON.
    Invalid,
    Read {
        manager: PackageManager,
        /// In the order the file lists them.
        scripts: Vec<RunConfig>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageManager {
    Npm,
    Pnpm,
    Yarn,
    Bun,
}

impl PackageManager {
    const ALL: [Self; 4] = [Self::Npm, Self::Pnpm, Self::Yarn, Self::Bun];

    /// The program's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }

    /// The files it keeps the installed versions in. A project that moved to another package
    /// manager may still have npm's, so npm's are looked for last.
    const LOCKFILES: [(&str, Self); 6] = [
        ("pnpm-lock.yaml", Self::Pnpm),
        ("yarn.lock", Self::Yarn),
        ("bun.lock", Self::Bun),
        ("bun.lockb", Self::Bun),
        ("package-lock.json", Self::Npm),
        ("npm-shrinkwrap.json", Self::Npm),
    ];

    /// The one a `packageManager` field names, such as `pnpm@9.1.0`.
    fn named(field: &str) -> Option<Self> {
        let name = field.split('@').next()?;
        Self::ALL.into_iter().find(|manager| manager.name() == name)
    }

    /// The one whose lockfile the worktree at `root` has, or npm.
    fn locking(git: &dyn GitBackend, root: &Path) -> Result<Self> {
        for (file, manager) in Self::LOCKFILES {
            if git.read_file(root, Path::new(file))? != Version::Missing {
                return Ok(manager);
            }
        }
        Ok(Self::Npm)
    }
}

/// The parts of the file this reads.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Package {
    package_manager: Entry,
    scripts: IndexMap<String, Entry>,
}

/// A value that should be text, and is skipped when it isn't.
#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Text(String),
    Other(IgnoredAny),
}

impl Default for Entry {
    fn default() -> Self {
        Self::Other(IgnoredAny)
    }
}

impl PackageFile {
    /// Reads the one in the worktree at `root`. This runs nothing.
    pub(crate) fn read_in(git: &dyn GitBackend, root: &Path) -> Result<Self> {
        let text = match git.read_file(root, Path::new(PACKAGE_FILE))? {
            Version::Text(text) => text,
            Version::Missing => return Ok(Self::Missing),
            Version::Binary(_) => return Ok(Self::Invalid),
        };
        let package: Package = match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
            Ok(package) => package,
            // JSON of another shape, such as a list of scripts, has none to offer.
            Err(error) if error.is_data() => Package::default(),
            Err(_) => return Ok(Self::Invalid),
        };
        let named = match &package.package_manager {
            Entry::Text(field) => PackageManager::named(field),
            Entry::Other(_) => None,
        };
        let manager = match named {
            Some(manager) => manager,
            None => PackageManager::locking(git, root)?,
        };
        let scripts = package.scripts.into_iter();
        let scripts = scripts.filter_map(|(name, script)| match script {
            Entry::Text(script) => Some(RunConfig {
                command: format!("{} run {}", manager.name(), quoted(&name)),
                name,
                kind: RunKind::Script,
                script: Some(script),
            }),
            Entry::Other(_) => None,
        });
        Ok(Self::Read {
            manager,
            scripts: scripts.collect(),
        })
    }

    pub fn scripts(&self) -> &[RunConfig] {
        match self {
            Self::Read { scripts, .. } => scripts,
            Self::Missing | Self::Invalid => &[],
        }
    }
}

/// `name` as one word to the user's shell, which is cmd on Windows.
fn quoted(name: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.:/@+,".contains(c);
    if !name.is_empty() && name.chars().all(plain) {
        name.into()
    } else if cfg!(windows) {
        format!("\"{name}\"")
    } else {
        format!("'{}'", name.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests;
