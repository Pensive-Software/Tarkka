//! A backend with sample plugins, for the Plugins page's tests and mocks.

use std::{path::PathBuf, sync::Mutex};

use model::{
    FoldersOff, FoundFolder, LanguageGroup, LanguageServerBackend, Notice, OptionKind, Origin,
    PluginChoices, PluginFolder, PluginPermission, PluginSource, PluginSummary, ProgressSender,
    ServerOption, ServerOptions, ServerProvider, Starting, Trusted, Workspace,
};

/// Lists the sample plugins, starts nothing, and remembers what it's told.
pub(crate) struct SamplePlugins {
    pub installed: Mutex<Vec<PluginSummary>>,
    /// What the user can choose for each server.
    pub options: Vec<ServerOption>,
    /// Each time it's told which folders are off.
    pub told: Mutex<Vec<FoldersOff>>,
    /// Each time it's told which plugins are trusted.
    pub told_trusted: Mutex<Vec<Trusted>>,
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
            options: Vec::new(),
            told: Mutex::default(),
            told_trusted: Mutex::default(),
            refreshed: Mutex::default(),
            failing: Mutex::default(),
            downloads: Mutex::default(),
            changed: Mutex::default(),
        }
    }
}

impl SamplePlugins {
    pub const ID: &str = "soopy-java";
    pub const FINGERPRINT: &str = "3f2a9c41d07be5a8c6e1f0b94d2a7e53";

    /// The server has an option of each kind that isn't a choice.
    pub fn with_options() -> Self {
        let option = |key: &str, name: &str, description: &str, kind| ServerOption {
            key: key.into(),
            name: name.into(),
            description: description.into(),
            kind,
        };
        Self {
            options: vec![
                option(
                    "jdk",
                    "JDK",
                    "The one the project is compiled against, and its build runs on",
                    OptionKind::Jdk,
                ),
                option(
                    "excluded",
                    "Excluded folders",
                    "What's in a folder with one of these names isn't indexed",
                    OptionKind::Strings,
                ),
                option(
                    "classpath",
                    "More of the classpath",
                    "Jars and class folders to compile against, beside those the build names",
                    OptionKind::Paths,
                ),
            ],
            ..Self::default()
        }
    }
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
                options: self.options.clone(),
                revision: String::new(),
            })
            .collect()
    }

    fn start(
        &self,
        _: Workspace<'_>,
        provider: &str,
        _: &ServerOptions,
        _: ProgressSender,
    ) -> Starting {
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

    fn set_plugin_trusted(&self, trusted: Trusted) {
        self.told_trusted.lock().unwrap().push(trusted);
    }
}

/// One that reads nothing, and one that reads folders and asks for a permission.
fn plugins() -> Vec<PluginSummary> {
    let folder = |kind: &str, label: &str, why: &str, found: &[&str]| PluginFolder {
        kind: kind.into(),
        label: label.into(),
        why: why.into(),
        found: (found.iter().map(PathBuf::from))
            .map(|path| FoundFolder {
                name: path.file_name().map(|name| name.to_string_lossy().into()),
                path,
            })
            .collect(),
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
        permissions: Vec::new(),
        fingerprint: "a0".repeat(16),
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
        permissions: vec![PluginPermission {
            kind: "network".into(),
            label: "Download files".into(),
            why: "To download the libraries a build file names that aren't on this machine yet"
                .into(),
        }],
        fingerprint: SamplePlugins::FINGERPRINT.into(),
    };
    vec![reads_nothing, java]
}
