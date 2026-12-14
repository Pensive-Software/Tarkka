//! `plugin.toml`, which says what a plugin is and what it adds to Tarkka.

use std::path::{Component, Path, PathBuf};

use anyhow::{Result, bail};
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
}

/// A language server a plugin adds: a WASI command component that speaks the Language Server
/// Protocol on its standard input and output.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguageServer {
    /// Its provider ID, unique among every server Tarkka knows, in lowercase letters, digits and
    /// dashes.
    pub id: String,
    pub name: String,
    /// The component to run, relative to the plugin's folder.
    pub module: PathBuf,
    /// The registry's IDs or aliases for the languages it analyzes, such as `java`.
    pub languages: Vec<String>,
    /// The settings page it's listed on, which servers for the same languages share.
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

/// A choice the user makes about how a server runs, given to it in `initializationOptions`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerOption {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Each value with its label, the default first.
    pub choices: Vec<Choice>,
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
                if option.choices.is_empty() {
                    bail!(
                        "option {} of language server {} has no choices",
                        option.key,
                        server.id
                    );
                }
            }
        }
        Ok(())
    }
}

fn check_id(key: &str, id: &str) -> Result<()> {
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
mod tests {
    use super::*;

    const JAVA: &str = r#"
id = "soopy-java"
name = "Soopy Java"
version = "0.1.0"

[[language_server]]
id = "soopy-java"
name = "Soopy Java"
module = "soopy-java.wasm"
languages = ["java"]
group = { id = "java", name = "Java" }

[[language_server.option]]
key = "inspections"
name = "Inspections"
choices = [{ value = "all", label = "All" }, { value = "errors", label = "Errors only" }]
"#;

    #[test]
    fn a_manifest_lists_its_servers_and_their_options() {
        let manifest = Manifest::parse(JAVA).unwrap();
        let [server] = manifest.language_servers.as_slice() else {
            panic!("{manifest:?}");
        };
        assert_eq!(server.languages, ["java"]);
        assert_eq!(server.group.name, "Java");
        assert_eq!(server.options[0].choices[0].value, "all");
    }

    #[test]
    fn a_module_outside_the_plugin_is_refused() {
        for module in ["../other/server.wasm", "/usr/lib/server.wasm", ""] {
            let text = JAVA.replace("soopy-java.wasm", module);
            assert!(Manifest::parse(&text).is_err(), "{module}");
        }
    }

    #[test]
    fn ids_are_plain() {
        let text = JAVA.replace("id = \"soopy-java\"\nname", "id = \"Soopy Java\"\nname");
        assert!(Manifest::parse(&text).is_err());
    }

    #[test]
    fn unknown_keys_are_refused() {
        assert!(Manifest::parse(&format!("{JAVA}\nnetwork = true\n")).is_err());
    }
}
