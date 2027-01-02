//! The language server backend: it starts rust-analyzer and tsgo over the Language Server
//! Protocol, from the pinned releases it installs in a folder of its own. A server in a project,
//! such as one in `node_modules`, never runs, as a pull request could plant one. One that analyzes
//! a pull request runs in a sandbox, since the pull request can change what a server runs from the
//! repository, such as rust-analyzer's build scripts and proc macros. See [`policy`].
//!
//! It also starts the servers plugins add, which run as WebAssembly. Those of a plugin the user
//! hasn't trusted always run in a sandbox too, as that guards against the plugin. See the `plugin`
//! crate.

mod cargo_config;
#[cfg(any(windows, test))]
mod cargo_members;
mod cargo_progress;
mod install;
mod outside;
mod packages;
mod policy;
mod protocol;
mod servers;
mod session;
mod status;
mod uri;
mod wire;

use std::{
    collections::HashMap,
    fs,
    io::BufReader,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError, RwLock, RwLockReadGuard},
    thread,
};

use anyhow::{Context as _, Result, anyhow, bail};
use futures::{FutureExt, channel::oneshot, future};
use model::{
    FoldersOff, LanguageGroup, LanguageServerBackend, Notice, Origin, PluginChoices, PluginSource,
    PluginSummary, ProgressSender, ServerOptions, ServerProvider, SetupProgress, Severity, Started,
    Starting, Trusted, Workspace,
};
pub use plugin::{
    HOST_FLAG as PLUGIN_HOST_FLAG, HostCommand as PluginHost, run_host as run_plugin_host,
};
use plugin::{Plugin, PluginServers, bundled::Pin, cache};
use sandbox::folders::{prune, record, repository};

use install::Installs;
use packages::Packages;
use servers::{ServerCommand, ServerKind};
use session::{Server, Session};

/// Where plugins come from.
#[derive(Clone)]
pub struct Plugins {
    /// The folder the user installs them in.
    pub folder: PathBuf,
    /// Starts the process each server runs in.
    pub host: PluginHost,
    /// The URL of the server those that come with Tarkka are downloaded from.
    pub server: String,
    /// Lists a worktree's files, those Git ignores left out, for a plugin that runs its build.
    pub files: plugin::ListFiles,
}

impl std::fmt::Debug for Plugins {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plugins")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
pub struct LanguageServers {
    /// The cache folder.
    cache: RwLock<Option<PathBuf>>,
    source: Option<Plugins>,
    /// The plugins that come with Tarkka.
    pins: Vec<Pin>,
    found: RwLock<Found>,
    /// Held while the plugins are found again, so one that began earlier can't finish last.
    refreshing: Mutex<()>,
}

/// What's known of the plugins since they were last found.
#[derive(Debug, Default)]
struct Found {
    servers: PluginServers,
    /// The IDs of the plugins that come with Tarkka and have a copy in the plugins folder.
    local_copies: Vec<String>,
}

impl LanguageServers {
    /// It has only Tarkka's own servers, which are kept in the folder `cache`.
    pub fn new(cache: Option<PathBuf>) -> Self {
        Self {
            cache: RwLock::new(cache),
            ..Self::default()
        }
    }

    /// Also runs the plugins `source` finds, once
    /// [`refresh_plugins`](LanguageServerBackend::refresh_plugins) is called.
    pub fn with_plugins(self, source: Plugins) -> Self {
        let pins = plugin::bundled::pins().expect("a test reads bundled.json");
        self.with_plugins_and_pins(source, pins)
    }

    fn with_plugins_and_pins(mut self, source: Plugins, pins: Vec<Pin>) -> Self {
        let mut servers = PluginServers::default();
        servers.set_host(source.host.clone());
        servers.set_files(source.files.clone());
        self.found = RwLock::new(Found {
            servers,
            local_copies: Vec::new(),
        });
        self.source = Some(source);
        self.pins = pins;
        self
    }

    fn found(&self) -> RwLockReadGuard<'_, Found> {
        self.found.read().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn cache(&self) -> Option<PathBuf> {
        self.cache
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// A server already running keeps going from where it was. Refresh the plugins after, as
    /// they're unpacked there.
    pub fn set_cache(&self, cache: Option<PathBuf>) {
        *self.cache.write().unwrap_or_else(PoisonError::into_inner) = cache;
    }

    /// The plugins to run, with the IDs of those that come with Tarkka and have a copy in the
    /// plugins folder.
    fn find_plugins(
        &self,
        source: &Plugins,
        choices: &PluginChoices,
        problems: &mut Vec<anyhow::Error>,
    ) -> (Vec<Plugin>, Vec<String>) {
        let cache = self.cache();
        let found = plugin::discover(&source.folder, cache.as_deref());
        problems.extend(found.problems);
        // Those that come with Tarkka, or the user's copies of them, then the rest: the first
        // server for a language is the one used unless the user chooses.
        let (mut plugins, mut others) = (Vec::new(), Vec::new());
        let mut local_copies = Vec::new();
        for mut plugin in found.plugins {
            self.leave_out_owned(&mut plugin, problems);
            let id = &plugin.manifest.id;
            if ServerKind::named(id).is_some() {
                problems.push(anyhow!(
                    "{} is left out, as it's called {id}, like one of Tarkka's own",
                    plugin.manifest.name
                ));
            } else if self.pins.iter().any(|pin| pin.id == *id) {
                local_copies.push(id.clone());
                // Otherwise anything put in the folder could pass for one of Tarkka's.
                if choices.local.contains(id) {
                    plugins.push(plugin);
                }
            } else {
                others.push(plugin);
            }
        }
        for pin in self.pins_wanted(choices, &local_copies) {
            match cache.as_deref().map(|cache| pin.installed(cache)) {
                Some(Ok(Some(plugin))) => plugins.push(plugin),
                Some(Err(error)) => {
                    problems.push(error.context(format!("Couldn't use {}", pin.name)));
                }
                // It's downloaded next.
                Some(Ok(None)) | None => {}
            }
        }
        plugins.extend(others);
        (plugins, local_copies)
    }

    /// Takes out of `plugin`, from the plugins folder, each server only one that comes with Tarkka
    /// can have, unless it's a copy of that one.
    fn leave_out_owned(&self, plugin: &mut Plugin, problems: &mut Vec<anyhow::Error>) {
        let manifest = &mut plugin.manifest;
        manifest.language_servers.retain(|server| {
            let owners: Vec<_> = (self.pins.iter())
                .filter(|pin| pin.owns_server(&server.id))
                .collect();
            let is_copy = owners.iter().any(|pin| pin.id == manifest.id);
            let Some(owner) = owners.first().filter(|_| !is_copy) else {
                return true;
            };
            problems.push(anyhow!(
                "{}'s language server {} is left out, as only {}, which comes with Tarkka, can \
                 have one called that",
                manifest.name,
                server.id,
                owner.name
            ));
            false
        });
    }

    /// Those that aren't replaced by a copy in the plugins folder.
    fn pins_wanted<'a>(
        &'a self,
        choices: &'a PluginChoices,
        local_copies: &'a [String],
    ) -> impl Iterator<Item = &'a Pin> {
        (self.pins.iter())
            .filter(|pin| !(choices.local.contains(&pin.id) && local_copies.contains(&pin.id)))
    }
}

/// Says that some of what plugins do fails while Tarkka runs as administrator.
fn elevated_notice() -> Notice {
    Notice {
        severity: Severity::Warning,
        origin: Origin::Language,
        title: "Plugins work only in part while Tarkka runs as administrator".into(),
        detail: Some(
            "Windows doesn't tell their sandboxes which drive a folder is on, so they can read \
             and write files but can't list folders, or make, rename or remove them. Start \
             Tarkka without administrator rights for them to work fully."
                .into(),
        ),
    }
}

impl LanguageServerBackend for LanguageServers {
    fn providers(&self) -> Vec<ServerProvider> {
        ServerKind::ALL
            .into_iter()
            .map(|kind| {
                let languages = kind.languages();
                ServerProvider {
                    id: kind.program().into(),
                    label: kind.program().into(),
                    languages: languages.ids.iter().map(|&id| id.into()).collect(),
                    group: LanguageGroup {
                        id: languages.group.into(),
                        name: languages.group_name.into(),
                    },
                    options: Vec::new(),
                    revision: String::new(),
                }
            })
            .chain(self.found().servers.providers())
            .collect()
    }

    /// Installing can wait minutes for a download or another Tarkka's install, so it runs on a
    /// thread of its own rather than holding one other work needs.
    /// None of its own servers has options yet. A plugin's get theirs as they start.
    fn start(
        &self,
        workspace: Workspace<'_>,
        provider: &str,
        options: &ServerOptions,
        progress: ProgressSender,
    ) -> Starting {
        let plugins = &self.found().servers;
        if plugins.has(provider) {
            return plugins.start(workspace, provider, options, self.cache(), progress);
        }
        let Some(kind) = ServerKind::named(provider) else {
            return future::ready(Err(anyhow!(
                "Tarkka doesn't know a language server called {provider}"
            )))
            .boxed();
        };
        let folder = self.cache().as_deref().map(cache::servers);
        let (at, sandboxed) = (workspace.folder.to_path_buf(), workspace.sandboxed);
        let opened_from = workspace.opened_from.map(Path::to_path_buf);
        let (answer, answered) = oneshot::channel();
        let spawned = thread::Builder::new()
            .name(format!("{} start", kind.program()))
            .spawn(move || {
                let installed = install(kind, folder);
                // Tarkka stopped waiting, as when the language was turned off while this
                // installed, so the server isn't run only to be stopped.
                if answer.is_canceled() {
                    return;
                }
                answer
                    .send(installed.and_then(|(command, folder)| {
                        let workspace = Workspace {
                            folder: &at,
                            opened_from: opened_from.as_deref(),
                            sandboxed,
                        };
                        run(kind, workspace, &command, &folder, progress)
                    }))
                    .ok();
            });
        if let Err(error) = spawned {
            return future::ready(Err(error.into())).boxed();
        }
        async move {
            answered
                .await
                .unwrap_or_else(|_| Err(anyhow!("{} stopped starting", kind.program())))
        }
        .boxed()
    }

    fn checkouts(&self, worktree: &Path) -> Result<PathBuf> {
        let cache = self.cache().context(
            "There's no folder to keep a pull request's files in. Set cache.folder in \
             settings.toml to choose one",
        )?;
        let checkouts = checkouts(&cache::servers(&cache));
        prune(&checkouts);
        record(&checkouts, &repository(worktree))
    }

    fn plugins(&self) -> Vec<PluginSummary> {
        // Copies, as looking for the folders they read can take a while, and the main thread
        // waits to change `found`.
        let (servers, local_copies) = {
            let found = self.found();
            (found.servers.clone(), found.local_copies.clone())
        };
        let mut running: HashMap<_, _> = (servers.plugins().into_iter())
            .map(|plugin| (plugin.id.clone(), plugin))
            .collect();
        let own = ServerKind::ALL.into_iter().map(|kind| PluginSummary {
            id: kind.program().into(),
            name: kind.program().into(),
            version: install::version(kind).unwrap_or_default(),
            description: format!(
                "Diagnostics, hints, hovers and go to definition in {} files",
                kind.languages().group_name
            ),
            source: PluginSource::Tarkka,
            has_local_copy: false,
            servers: vec![kind.program().into()],
            folders: Vec::new(),
            permissions: Vec::new(),
            fingerprint: String::new(),
        });
        let mut plugins: Vec<_> = own.collect();
        for pin in &self.pins {
            let mut plugin = running.remove(&pin.id).unwrap_or_else(|| PluginSummary {
                id: pin.id.clone(),
                name: pin.name.clone(),
                version: pin.version.clone(),
                description: pin.description.clone(),
                source: PluginSource::Bundled,
                has_local_copy: false,
                servers: Vec::new(),
                folders: Vec::new(),
                permissions: Vec::new(),
                fingerprint: String::new(),
            });
            plugin.has_local_copy = local_copies.contains(&pin.id);
            plugins.push(plugin);
        }
        let mut installed: Vec<_> = running.into_values().collect();
        installed.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        plugins.extend(installed);
        plugins
    }

    fn refresh_plugins(&self, choices: &PluginChoices) -> Vec<Notice> {
        let Some(source) = &self.source else {
            return Vec::new();
        };
        let _one_at_a_time = (self.refreshing.lock()).unwrap_or_else(PoisonError::into_inner);
        let mut problems = Vec::new();
        let (plugins, local_copies) = self.find_plugins(source, choices, &mut problems);
        let any = !plugins.is_empty();
        let own: Vec<&str> = ServerKind::ALL.iter().map(|kind| kind.program()).collect();
        {
            let mut found = self.found.write().unwrap_or_else(PoisonError::into_inner);
            found.local_copies = local_copies;
            problems.extend(found.servers.replace(plugins, &own));
        }
        if let Some(cache) = self.cache() {
            plugin::bundled::prune(&cache, &self.pins);
        }
        let title = "A plugin couldn't be loaded";
        let mut notices: Vec<_> = (problems.iter())
            .map(|problem| Notice::failed(title, Origin::Language, problem))
            .collect();
        if any && sandbox::elevated() {
            notices.push(elevated_notice());
        }
        notices
    }

    fn fetch_plugins(&self, choices: &PluginChoices) -> (bool, Vec<Notice>) {
        let (Some(source), Some(cache)) = (&self.source, self.cache()) else {
            return (false, Vec::new());
        };
        let local_copies = self.found().local_copies.clone();
        let (mut fetched, mut notices) = (false, Vec::new());
        for pin in self.pins_wanted(choices, &local_copies) {
            let is_here = matches!(pin.installed(&cache), Ok(Some(_)));
            if is_here || choices.off.contains(&pin.id) {
                continue;
            }
            match pin.install(&cache, &source.server) {
                Ok(_) => fetched = true,
                Err(error) => {
                    let title = format!("Couldn't download {}", pin.name);
                    notices.push(Notice::failed(title, Origin::Language, &error));
                }
            }
        }
        (fetched, notices)
    }

    fn watch_plugins(&self, changed: Box<dyn Fn() + Send>) -> Result<Box<dyn Send>> {
        let Some(source) = &self.source else {
            return Ok(Box::new(()));
        };
        // One that isn't there can't be watched, and it's where the user puts the first.
        fs::create_dir_all(&source.folder)
            .with_context(|| format!("Couldn't make {}", source.folder.display()))?;
        Ok(Box::new(plugin::watch(&source.folder, move |_| changed())?))
    }

    fn set_plugin_folders_off(&self, off: FoldersOff) {
        (self.found.write().unwrap_or_else(PoisonError::into_inner))
            .servers
            .set_folders_off(&off);
    }

    fn set_plugin_trusted(&self, trusted: Trusted) {
        (self.found.write().unwrap_or_else(PoisonError::into_inner))
            .servers
            .set_trusted(trusted);
    }
}

/// Installs `kind` into `folder` when it isn't there, and says how to run it, and the folder.
fn install(kind: ServerKind, folder: Option<PathBuf>) -> Result<(ServerCommand, PathBuf)> {
    let Some(folder) = folder else {
        bail!(
            "There's no folder to install {} in. Set cache.folder in settings.toml to choose one",
            kind.program()
        );
    };
    let command = Installs::new(folder.clone())
        .install_for(kind)
        .with_context(|| format!("Couldn't set up {} support", kind.languages().label))?;
    Ok((command, folder))
}

/// Holds a folder for each repository with the checkouts of its pull requests, given the folder
/// servers are installed in.
fn checkouts(servers: &Path) -> PathBuf {
    servers.join("pull-requests")
}

/// Starts `kind` for `workspace` with `command`, with the folders of its sandbox in `folder`,
/// telling `progress` about the work it does.
fn run(
    kind: ServerKind,
    workspace: Workspace<'_>,
    command: &ServerCommand,
    folder: &Path,
    progress: ProgressSender,
) -> Result<Started> {
    let root_uri = uri::folder_uri(workspace.folder)?;
    let packages = match workspace.opened_from {
        Some(worktree) if kind == ServerKind::TsGo => packages::link(workspace.folder, worktree)
            .unwrap_or_else(|error| {
                eprintln!("Couldn't link the packages a pull request uses: {error:#}");
                Packages::default()
            }),
        _ => Packages {
            folders: Vec::new(),
            all_found: true,
        },
    };
    let launch = policy::launch(kind, workspace, command, folder, packages.folders)?;
    let setup = SetupProgress::new(&progress);
    let mut child = launch
        .command
        .spawn_reporting(&|fraction| setup.report(fraction))
        .with_context(|| format!("Couldn't run {}", command.program.display()))?;
    drop(setup);
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        bail!("{} has no standard input or output", kind.program());
    };
    Session::start(
        kind.program(),
        root_uri,
        BufReader::new(stdout),
        stdin,
        Server {
            process: Some(child),
            lockfile: launch.lockfile,
            cargo: launch.cargo,
            // Each import of a package it can't find would be one.
            hides_problems: !packages.all_found,
        },
        progress,
    )
}

#[cfg(test)]
mod tests;
