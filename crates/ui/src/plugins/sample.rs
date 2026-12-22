//! A backend with one sample plugin that reads folders, for the Plugins page's tests and mocks.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use model::{
    FoldersOff, LanguageServerBackend, PluginFolder, PluginSummary, ProgressSender, ServerOptions,
    ServerProvider, Starting,
};

/// Lists the sample plugin, starts nothing, and remembers each time it's told what's off.
#[derive(Debug, Default)]
pub(crate) struct SamplePlugins {
    pub told: Mutex<Vec<FoldersOff>>,
}

impl SamplePlugins {
    pub const ID: &str = "soopy-java";
}

impl LanguageServerBackend for SamplePlugins {
    fn providers(&self) -> Vec<ServerProvider> {
        Vec::new()
    }

    fn start(&self, _: &Path, provider: &str, _: &ServerOptions, _: ProgressSender) -> Starting {
        let error = anyhow::anyhow!("There's no server called {provider}");
        Box::pin(std::future::ready(Err(error)))
    }

    fn plugins(&self) -> Vec<PluginSummary> {
        let folder = |kind: &str, label: &str, why: &str, found: &[&str]| PluginFolder {
            kind: kind.into(),
            label: label.into(),
            why: why.into(),
            found: found.iter().map(PathBuf::from).collect(),
        };
        let reads_nothing = PluginSummary {
            id: "markdown-lint".into(),
            name: "Markdown lint".into(),
            version: "0.3.0".into(),
            description: "Checks Markdown".into(),
            folders: Vec::new(),
        };
        let java = PluginSummary {
            id: Self::ID.into(),
            name: "Soopy Java".into(),
            version: "0.1.0".into(),
            description: "Java, indexed as you type".into(),
            folders: vec![
                folder(
                    "jdks",
                    "Installed JDKs",
                    "To compile against the JDK a project names",
                    &[
                        "/usr/lib/jvm/java-17-openjdk",
                        "/usr/lib/jvm/java-21-openjdk",
                        "/home/sam/.jdks/temurin-25",
                    ],
                ),
                folder(
                    "maven-repository",
                    "Maven repository",
                    "To read the libraries Maven downloaded",
                    &["/home/sam/.m2/repository"],
                ),
                folder(
                    "gradle-caches",
                    "Gradle dependencies",
                    "To read the libraries Gradle downloaded",
                    &[],
                ),
            ],
        };
        vec![reads_nothing, java]
    }

    fn set_plugin_folders_off(&self, off: FoldersOff) {
        self.told.lock().unwrap().push(off);
    }
}
