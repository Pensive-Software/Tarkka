//! What a project shares in `.tarkka/project.toml`: its run configurations, as `[[run]]` tables,
//! and the branch its work starts from.

use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, value};

use crate::{GitBackend, Version};

/// Where a project keeps its own settings, relative to its root.
pub const PROJECT_FILE: &str = ".tarkka/project.toml";

/// A command the Run button can start, under the name its picker shows.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RunConfig {
    pub name: String,
    pub command: String,
    /// Not in the file, since which file it's in says.
    #[serde(skip)]
    pub kind: RunKind,
    /// What a [`RunKind::Script`] does, which its command only names.
    #[serde(skip)]
    pub script: Option<String>,
}

impl RunConfig {
    /// What to show beside its name.
    pub fn does(&self) -> &str {
        self.script.as_ref().unwrap_or(&self.command)
    }
}

/// Where a run configuration comes from. Two of different kinds can have the same name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RunKind {
    /// Shared with everyone who opens the project, in its `PROJECT_FILE`.
    #[default]
    Project,
    /// The user's own, kept with their settings for the project.
    Local,
    /// A script in the project's `PACKAGE_FILE`, which Tarkka reads and never changes.
    Script,
}

impl RunKind {
    /// Every kind, as the picker and Settings list them.
    pub const ALL: [RunKind; 3] = [RunKind::Project, RunKind::Local, RunKind::Script];
    /// The kinds Tarkka saves.
    pub const SAVED: [RunKind; 2] = [RunKind::Project, RunKind::Local];
}

/// The parts of a project file this crate reads. Other tables are left for their readers.
#[derive(Debug, Default, Deserialize)]
pub struct ProjectFile {
    /// In the order the file lists them.
    #[serde(default)]
    pub run: Vec<RunConfig>,
    /// The branch the project's work starts from, so a branch's own commits are the ones since
    /// it. It's a branch's name, without its remote. Unset, Tarkka guesses.
    pub base_branch: Option<String>,
}

/// A run configuration given a new name, for its table in the project file to follow it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

impl ProjectFile {
    pub fn parse(text: &str) -> Result<Self> {
        Ok(toml::from_str(text)?)
    }

    /// `text`, a project file, with `run` as its run configurations and the rest as it was. A
    /// configuration whose table was already there keeps it, with its comments and any keys this
    /// version doesn't read, including one `renamed` since.
    pub fn with_run(text: &str, run: &[RunConfig], renamed: Option<&Rename>) -> Result<String> {
        let mut document = text.parse::<DocumentMut>()?;
        let mut before = match document.remove("run") {
            Some(Item::ArrayOfTables(tables)) => tables.into_iter().collect(),
            _ => Vec::new(),
        };
        if !run.is_empty() {
            let mut tables = ArrayOfTables::new();
            for config in run {
                let was = match renamed {
                    Some(rename) if rename.to == config.name => &rename.from,
                    _ => &config.name,
                };
                let kept = before.iter().position(|table: &Table| {
                    table.get("name").and_then(Item::as_str) == Some(was)
                });
                let mut table = kept.map_or_else(Table::new, |index| before.remove(index));
                table["name"] = value(&config.name);
                table["command"] = value(&config.command);
                tables.push(table);
            }
            document.insert("run", Item::ArrayOfTables(tables));
        }
        Ok(document.to_string())
    }

    /// The base branch the project file in the worktree at `worktree` names, if it has one.
    pub(crate) fn base_branch_in(git: &dyn GitBackend, worktree: &Path) -> Result<Option<String>> {
        Ok(match git.read_file(worktree, Path::new(PROJECT_FILE))? {
            Version::Text(text) => Self::parse(&text)?
                .base_branch
                .filter(|name| !name.is_empty()),
            Version::Missing | Version::Binary(_) => None,
        })
    }
}

#[cfg(test)]
mod tests;
