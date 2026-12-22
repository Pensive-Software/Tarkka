//! The language server backend: it starts rust-analyzer and tsgo over the Language Server
//! Protocol, from the pinned releases it installs in a folder of its own. A server in a project,
//! such as one in `node_modules`, never runs, as a repository under review could plant one. Each
//! runs in a sandbox, since what a server runs from the repository, such as rust-analyzer's build
//! scripts and proc macros, a pull request under review can change. See [`policy`].
//!
//! It also starts the servers plugins add, which run as WebAssembly in a sandbox. See the
//! `plugin` crate.

mod cargo_config;
mod install;
mod policy;
mod protocol;
mod servers;
mod session;
mod uri;
mod wire;

use std::{
    io::BufReader,
    path::{Path, PathBuf},
    sync::{PoisonError, RwLock, RwLockReadGuard},
    thread,
};

use anyhow::{Context as _, Result, anyhow, bail};
use futures::{FutureExt, channel::oneshot, future};
use model::{
    FoldersOff, LanguageGroup, LanguageServerBackend, PluginSummary, ProgressSender, ServerOptions,
    ServerProvider, SetupProgress, Started, Starting,
};
use plugin::PluginServers;
pub use plugin::{
    HOST_FLAG as PLUGIN_HOST_FLAG, HostCommand as PluginHost, run_host as run_plugin_host,
};

use install::Installs;
use servers::{ServerCommand, ServerKind};
use session::Session;

#[derive(Debug, Default)]
pub struct LanguageServers {
    /// Where servers are installed, if anywhere.
    folder: RwLock<Option<PathBuf>>,
    plugins: RwLock<PluginServers>,
}

impl LanguageServers {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder: RwLock::new(folder),
            plugins: RwLock::default(),
        }
    }

    /// Adds the servers of the plugins installed in `folder`, each run in a process `host`
    /// starts, returning why any plugin or server was left out. Call it before
    /// [`LanguageServerBackend::providers`], which Settings reads once.
    pub fn load_plugins(&self, folder: &Path, host: PluginHost) -> Vec<anyhow::Error> {
        let found = plugin::discover(folder);
        let builtin: Vec<&str> = ServerKind::ALL.iter().map(|kind| kind.program()).collect();
        let mut plugins = self.plugins.write().unwrap_or_else(PoisonError::into_inner);
        plugins.set_host(host);
        let mut problems = found.problems;
        problems.extend(plugins.add(found.plugins, &builtin));
        problems
    }

    fn plugins(&self) -> RwLockReadGuard<'_, PluginServers> {
        self.plugins.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Where servers are installed.
    pub fn folder(&self) -> Option<PathBuf> {
        self.folder
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Installs servers into `folder` from now on. A server already running keeps going from
    /// where it was.
    pub fn set_folder(&self, folder: Option<PathBuf>) {
        *self.folder.write().unwrap_or_else(PoisonError::into_inner) = folder;
    }
}

impl LanguageServerBackend for LanguageServers {
    fn providers(&self) -> Vec<ServerProvider> {
        ServerKind::ALL
            .into_iter()
            .map(|kind| ServerProvider {
                id: kind.program().into(),
                label: kind.program().into(),
                languages: kind.languages().iter().map(|&id| id.into()).collect(),
                group: LanguageGroup {
                    id: kind.group().into(),
                    name: kind.group_name().into(),
                },
                options: Vec::new(),
            })
            .chain(self.plugins().providers())
            .collect()
    }

    /// Installing can wait minutes for a download or another Tarkka's install, so it runs on a
    /// thread of its own rather than holding one other work needs.
    /// None of its own servers has options yet. A plugin's get theirs as they start.
    fn start(
        &self,
        worktree: &Path,
        provider: &str,
        options: &ServerOptions,
        progress: ProgressSender,
    ) -> Starting {
        if self.plugins().has(provider) {
            // Each plugin keeps its data, and its compiled modules, next to the servers Tarkka
            // installs.
            return self
                .plugins()
                .start(worktree, provider, options, self.folder(), progress);
        }
        let Some(kind) = ServerKind::named(provider) else {
            return future::ready(Err(anyhow!(
                "Tarkka doesn't know a language server called {provider}"
            )))
            .boxed();
        };
        let (worktree, folder) = (worktree.to_path_buf(), self.folder());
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
                        run(kind, &worktree, &command, &folder, progress)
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

    fn plugins(&self) -> Vec<PluginSummary> {
        self.plugins().plugins()
    }

    fn set_plugin_folders_off(&self, off: FoldersOff) {
        (self.plugins.write().unwrap_or_else(PoisonError::into_inner)).set_folders_off(&off);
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
        .with_context(|| format!("Couldn't set up {} support", kind.label()))?;
    Ok((command, folder))
}

/// Starts `kind` for `worktree` with `command`, in a sandbox whose folders are in `folder`, telling
/// `progress` about the work it does.
fn run(
    kind: ServerKind,
    worktree: &Path,
    command: &ServerCommand,
    folder: &Path,
    progress: ProgressSender,
) -> Result<Started> {
    let root_uri = uri::folder_uri(worktree)?;
    let sandboxed = policy::command(kind, worktree, command, folder)?;
    let setup = SetupProgress::new(&progress);
    let mut child = sandboxed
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
        Some(child),
        sandboxed.lockfile,
        progress,
    )
}

#[cfg(test)]
mod tests;
