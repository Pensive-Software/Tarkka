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
}

/// Whose a run configuration is. A project's and a local one can have the same name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RunKind {
    /// Shared with everyone who opens the project, in its `PROJECT_FILE`.
    #[default]
    Project,
    /// The user's own, kept with their settings for the project.
    Local,
}

impl RunKind {
    /// Both kinds, the project's first, as the picker and Settings list them.
    pub const ALL: [RunKind; 2] = [RunKind::Project, RunKind::Local];

    /// The kind this one isn't.
    pub fn other(self) -> RunKind {
        match self {
            RunKind::Project => RunKind::Local,
            RunKind::Local => RunKind::Project,
        }
    }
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
            Version::Missing | Version::Binary => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_each_run_table_in_order_and_ignores_other_tables() {
        let text = r#"
            icon = "logo.svg"

            [[run]]
            name = "tarkka"
            command = "cargo run"

            [[run]]
            name = "mocks"
            command = "cargo mocks"
        "#;
        let names: Vec<String> = ProjectFile::parse(text)
            .unwrap()
            .run
            .into_iter()
            .map(|config| config.name)
            .collect();
        assert_eq!(names, ["tarkka", "mocks"]);
    }

    #[test]
    fn a_file_without_run_tables_has_none() {
        let file = ProjectFile::parse("icon = \"logo.svg\"\n").unwrap();
        assert!(file.run.is_empty());
    }

    #[test]
    fn writing_run_configurations_keeps_the_rest_of_the_file() {
        let text = "# Shared with the team\nbase_branch = \"dev\"\n\n[[run]]\n# The app\nname = \"tarkka\"\ncommand = \"cargo run\"\nfolder = \"app\"\n\n[[run]]\nname = \"mocks\"\ncommand = \"cargo mocks\"\n";
        let config = |name: &str, command: &str| RunConfig {
            name: name.into(),
            command: command.into(),
            kind: RunKind::Project,
        };
        let run = [
            config("tarkka", "cargo run --release"),
            config("docs", "mdbook serve"),
        ];
        let written = ProjectFile::with_run(text, &run, None).unwrap();
        let file = ProjectFile::parse(&written).unwrap();
        assert_eq!(file.run, run);
        assert_eq!(file.base_branch.as_deref(), Some("dev"));
        for kept in ["# Shared with the team", "# The app", "folder = \"app\""] {
            assert!(written.contains(kept), "{kept} is gone from:\n{written}");
        }

        let none = ProjectFile::with_run(&written, &[], None).unwrap();
        assert!(!none.contains("[[run]]"), "{none}");
        assert!(none.contains("base_branch"));
    }

    #[test]
    fn a_renamed_run_configuration_keeps_its_table() {
        let text =
            "[[run]]\n# The app\nname = \"tarkka\"\ncommand = \"cargo run\"\nfolder = \"app\"\n";
        let run = [RunConfig {
            name: "app".into(),
            command: "cargo run".into(),
            kind: RunKind::Project,
        }];
        let renamed = Rename {
            from: "tarkka".into(),
            to: "app".into(),
        };
        let written = ProjectFile::with_run(text, &run, Some(&renamed)).unwrap();
        assert_eq!(ProjectFile::parse(&written).unwrap().run, run);
        for kept in ["# The app", "folder = \"app\""] {
            assert!(written.contains(kept), "{kept} is gone from:\n{written}");
        }
    }

    #[test]
    fn a_run_table_without_a_command_is_an_error() {
        assert!(ProjectFile::parse("[[run]]\nname = \"tarkka\"\n").is_err());
    }
}
