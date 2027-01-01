//! `plugin.toml`, which says what a plugin is and what it adds to Tarkka.

use std::path::{Component, Path, PathBuf};

use anyhow::{Result, bail};
use plugin_protocol::{build_folder, folder_kind, permission_kind};
use serde::Deserialize;

/// What a plugin's `plugin.toml` declares.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Unique among installed plugins, in lowercase letters, digits and dashes.
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// The language servers it adds, written as `[[language_server]]` tables.
    #[serde(default, rename = "language_server")]
    pub language_servers: Vec<LanguageServer>,
    /// Folders outside the worktree its servers read, such as the JDKs, written as `[[folder]]`
    /// tables.
    #[serde(default, rename = "folder")]
    pub folders: Vec<FolderRequest>,
    /// What its servers may do beyond reading, such as download files, written as
    /// `[[permission]]` tables. Tarkka grants them only to a plugin it trusts. One it doesn't
    /// still runs, without them.
    #[serde(default, rename = "permission")]
    pub permissions: Vec<PermissionRequest>,
}

/// A permission a plugin asks for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionRequest {
    pub kind: PermissionKind,
    /// What the plugin does with it, which the plugins page shows.
    pub why: String,
}

/// A kind of permission, which a plugin Tarkka trusts may be granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionKind {
    /// Downloading files over HTTPS, from anywhere but this machine and its network.
    Network,
    /// Running the worktree's own build tool, in a sandbox of its own.
    BuildTools,
}

impl PermissionKind {
    /// Its name in `plugin.toml` and the protocol.
    pub fn key(self) -> &'static str {
        match self {
            Self::Network => permission_kind::NETWORK,
            Self::BuildTools => permission_kind::BUILD_TOOLS,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Network => "Download files",
            Self::BuildTools => "Run the project's build",
        }
    }
}

/// A folder of the user's a plugin asks to read. It names a kind, and Tarkka finds the folders of
/// that kind itself, so a plugin can't name any other.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderRequest {
    pub kind: FolderKind,
    /// Where the plugin sees it, such as `/jdks`.
    pub guest: String,
    /// What the plugin reads in it, which the plugins page shows.
    pub why: String,
}

/// A kind of folder Tarkka knows where to find, whose files are code anyone can download, never
/// the user's settings or credentials.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FolderKind {
    /// Every JDK installed, each in a folder of its own named as it's installed, such as
    /// `/jdks/jdk-21.0.2`.
    Jdks,
    /// Maven's local repository, `~/.m2/repository`, without the `settings.xml` beside it.
    MavenRepository,
    /// The dependencies Gradle downloaded, `caches/modules-2` in Gradle's home, without the
    /// `gradle.properties` there.
    GradleCaches,
}

impl FolderKind {
    pub const ALL: [Self; 3] = [Self::Jdks, Self::MavenRepository, Self::GradleCaches];

    /// Its name in `plugin.toml` and settings.
    pub fn key(self) -> &'static str {
        match self {
            Self::Jdks => folder_kind::JDKS,
            Self::MavenRepository => folder_kind::MAVEN_REPOSITORY,
            Self::GradleCaches => folder_kind::GRADLE_CACHES,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Jdks => "Installed JDKs",
            Self::MavenRepository => "Maven repository",
            Self::GradleCaches => "Gradle dependencies",
        }
    }
}

/// A language server a plugin adds: a WebAssembly module, built for `wasm32-wasip1-threads`, that
/// answers the calls of the plugin protocol.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageServer {
    /// Its provider ID, unique among every server Tarkka knows, in lowercase letters, digits and
    /// dashes.
    pub id: String,
    pub name: String,
    /// The module to run, relative to the plugin's folder.
    pub module: PathBuf,
    /// The registry's IDs or aliases for the languages it analyzes, such as `java`.
    pub languages: Vec<String>,
    /// What the user knows its languages as. One at a time of the servers that share it analyzes
    /// them.
    pub group: Group,
    #[serde(default, rename = "option")]
    pub options: Vec<ServerOption>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    /// Its key in settings, such as `java`.
    pub id: String,
    /// Its name, such as "Java".
    pub name: String,
}

/// A choice the user makes about how a server runs, given to it in its `Start` call's options.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerOption {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub kind: OptionKind,
    /// Each value with its label, the default first, for a [`OptionKind::Choice`].
    #[serde(default)]
    pub choices: Vec<Choice>,
}

/// What the user gives for an option.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OptionKind {
    /// One of the manifest's choices.
    #[default]
    Choice,
    /// One of the JDKs on this machine, or none, for the plugin to choose. The manifest has to ask
    /// for the `jdks` folders too.
    Jdk,
    /// Any number of strings, such as arguments for a build.
    Strings,
    /// Any number of files and folders, which are lent read-only when they're outside the worktree.
    Paths,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

impl Manifest {
    /// Reads a manifest from the text of `plugin.toml`, and checks that what it names is usable.
    pub fn parse(text: &str) -> Result<Self> {
        let manifest: Self = toml::from_str(text)?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<()> {
        check_id("id", &self.id)?;
        let mut guests: Vec<&str> = vec![
            "/workspace",
            "/plugin",
            "/data",
            plugin_protocol::WORKTREE_DATA,
            build_folder::WORKTREE,
            build_folder::GRADLE,
            build_folder::MAVEN,
            plugin_protocol::LENT,
        ];
        for folder in &self.folders {
            let guest = folder.guest.as_str();
            let parts: Vec<&str> = guest.split('/').skip(1).collect();
            let plain = guest.starts_with('/')
                && !parts.is_empty()
                && (parts.iter()).all(|part| !part.is_empty() && *part != "." && *part != "..");
            if !plain {
                bail!(
                    "folder {}'s guest, {guest:?}, isn't a plain absolute path",
                    folder.kind.key()
                );
            }
            let nested = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}/"));
            if let Some(taken) = guests
                .iter()
                .find(|taken| nested(guest, taken) || nested(taken, guest))
            {
                bail!(
                    "folder {}'s guest, {guest}, overlaps {taken}",
                    folder.kind.key()
                );
            }
            guests.push(guest);
        }
        for (index, permission) in self.permissions.iter().enumerate() {
            if self.permissions[..index]
                .iter()
                .any(|asked| asked.kind == permission.kind)
            {
                bail!("permission {} is asked for twice", permission.kind.key());
            }
        }
        for server in &self.language_servers {
            check_id("language_server.id", &server.id)?;
            check_id("language_server.group.id", &server.group.id)?;
            if !is_inside(&server.module) {
                bail!(
                    "language server {}'s module, {}, isn't a path inside the plugin's folder",
                    server.id,
                    server.module.display()
                );
            }
            if server.languages.is_empty() {
                bail!("language server {} names no languages", server.id);
            }
            for option in &server.options {
                let problem = match option.kind {
                    OptionKind::Choice if option.choices.is_empty() => "has no choices",
                    OptionKind::Jdk | OptionKind::Strings | OptionKind::Paths
                        if !option.choices.is_empty() =>
                    {
                        "has choices, which only one of the kind choice has"
                    }
                    OptionKind::Jdk
                        if (self.folders.iter()).all(|folder| folder.kind != FolderKind::Jdks) =>
                    {
                        "is a JDK, but there's no [[folder]] of the kind jdks to have it lent"
                    }
                    _ => continue,
                };
                bail!(
                    "option {} of language server {} {problem}",
                    option.key,
                    server.id
                );
            }
        }
        Ok(())
    }
}

pub(crate) fn check_id(key: &str, id: &str) -> Result<()> {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if id.is_empty() || !id.chars().all(allowed) {
        bail!("{key} {id:?} must be lowercase letters, digits and dashes");
    }
    Ok(())
}

/// Whether `path` is relative and never climbs out of the folder it's relative to.
fn is_inside(path: &Path) -> bool {
    path.components().next().is_some()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

#[cfg(test)]
mod tests;
