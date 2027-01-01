//! A backend with sample plugins, for the Plugins page's tests and mocks.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use model::{
    FoldersOff, LanguageGroup, LanguageServerBackend, Notice, Origin, PluginChoices, PluginFolder,
    PluginSource, PluginSummary, ProgressSender, ServerOptions, ServerProvider, Starting,
};

/// Lists the sample plugins, starts nothing, and remembers what it's told.
pub(crate) struct SamplePlugins {
    pub installed: Mutex<Vec<PluginSummary>>,
    /// Each time it's told which folders are off.
    pub told: Mutex<Vec<FoldersOff>>,
    /// Each time it's asked to find the plugins.
    pub refreshed: Mutex<Vec<PluginChoices>>,
    /// How many downloads fail before one works, and how many there were.
    pub failing: Mutex<usize>,
    pub downloads: Mutex<usize>,
    /// What to call when `installed` changed, once something watches.
    pub changed: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl Default for SamplePlugins {
    fn default() -> Self {
        Self {
            installed: Mutex::new(plugins()),
            told: Mutex::default(),
            refreshed: Mutex::default(),
            failing: Mutex::default(),
            downloads: Mutex::default(),
            changed: Mutex::default(),
        }
    }
}

impl SamplePlugins {
    pub const ID: &str = "soopy-java";
}

impl std::fmt::Debug for SamplePlugins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SamplePlugins").finish_non_exhaustive()
    }
}

impl LanguageServerBackend for SamplePlugins {
    fn providers(&self) -> Vec<ServerProvider> {
        let installed = self.installed.lock().unwrap();
        let servers = installed.iter().flat_map(|plugin| &plugin.servers);
        servers
            .map(|id| ServerProvider {
                id: id.clone(),
                label: id.clone(),
                languages: vec!["java".into()],
                group: LanguageGroup {
                    id: "java".into(),
                    name: "Java".into(),
                },
                options: Vec::new(),
                revision: String::new(),
            })
            .collect()
    }

    fn start(&self, _: &Path, provider: &str, _: &ServerOptions, _: ProgressSender) -> Starting {
        let error = anyhow::anyhow!("There's no server called {provider}");
        Box::pin(std::future::ready(Err(error)))
    }

    fn plugins(&self) -> Vec<PluginSummary> {
        self.installed.lock().unwrap().clone()
    }

    fn refresh_plugins(&self, choices: &PluginChoices) -> Vec<Notice> {
        self.refreshed.lock().unwrap().push(choices.clone());
        Vec::new()
    }

    fn fetch_plugins(&self, _: &PluginChoices) -> (bool, Vec<Notice>) {
        *self.downloads.lock().unwrap() += 1;
        let mut failing = self.failing.lock().unwrap();
        if *failing == 0 {
            return (false, Vec::new());
        }
        *failing -= 1;
        let error = anyhow::anyhow!("There's no network");
        let notice = Notice::failed("Couldn't download it", Origin::Language, &error);
        (false, vec![notice])
    }

    fn watch_plugins(&self, changed: Box<dyn Fn() + Send>) -> anyhow::Result<Box<dyn Send>> {
        *self.changed.lock().unwrap() = Some(changed);
        Ok(Box::new(()))
    }

    fn set_plugin_folders_off(&self, off: FoldersOff) {
        self.told.lock().unwrap().push(off);
    }
}

/// One that reads nothing, and one that reads folders.
fn plugins() -> Vec<PluginSummary> {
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
        source: PluginSource::Bundled,
        has_local_copy: true,
        servers: Vec::new(),
        folders: Vec::new(),
    };
    let java = PluginSummary {
        id: SamplePlugins::ID.into(),
        name: "Soopy Java".into(),
        version: "0.1.0".into(),
        description: "Java, indexed as you type".into(),
        source: PluginSource::Installed,
        has_local_copy: false,
        servers: vec![SamplePlugins::ID.into()],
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
