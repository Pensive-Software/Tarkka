//! The Git, config, language server, terminal, update and forge backends Tarkka starts with: the
//! real ones on the desktop, and the sample ones in the browser and in a demo build.

#[cfg(not(feature = "demo"))]
use std::path::Path;
use std::{path::PathBuf, sync::Arc};

use gpui::App;

use model::{
    ConfigBackend, ForgeBackend, LanguageServerBackend, Projects, PtyBackend, RecentBackend,
    UpdateBackend,
};

pub struct Startup {
    pub projects: Box<dyn FnOnce(&mut App) -> Projects>,
    /// Repositories to open on top of the ones `projects` already has, before those remembered.
    pub paths: Vec<PathBuf>,
    /// Remembers the projects and tabs opened between launches. Without one, launch opens only `paths`.
    pub recent: Option<Arc<dyn RecentBackend>>,
    /// Where settings and themes are read and saved. Without one, every setting keeps its default.
    pub config: Option<Arc<dyn ConfigBackend>>,
    pub language_servers: Arc<dyn LanguageServerBackend>,
    /// Runs the user's shell in a terminal. Without one, Tarkka offers no terminal.
    pub pty: Option<Arc<dyn PtyBackend>>,
    /// Finds newer versions of Tarkka, and installs them where it can. Without one, it doesn't look.
    pub updates: Option<Arc<dyn UpdateBackend>>,
    /// Reads pull requests. Without one, Tarkka lists none.
    pub forge: Option<Arc<dyn ForgeBackend>>,
    /// Declares the settings the backends read, and keeps the backends following them. The app
    /// calls it before loading the settings file.
    pub settings: Box<dyn FnOnce(&mut App)>,
}

/// The repositories named on the command line and those opened before, read with the `git`
/// command, and the config folder in the home folder.
#[cfg(not(feature = "demo"))]
pub fn startup() -> Startup {
    let config = config::ConfigFolder::find();
    if config.is_none() {
        eprintln!("Couldn't find a home folder, so every setting uses its default");
    }
    let paths = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let recent = config::RecentFiles::find();
    if recent.is_none() {
        eprintln!("Couldn't find a home folder, so Tarkka won't remember the projects opened");
    }
    let git = Arc::new(git::GitCli::from_env().with_shell_path());
    let mut language_servers = lsp::LanguageServers::default();
    if let Some(config) = &config {
        match lsp::PluginHost::this_executable() {
            Ok(host) => {
                language_servers = language_servers.with_plugins(lsp::Plugins {
                    folder: config.plugins_dir(),
                    host,
                    server: update::SERVER.into(),
                    files: Arc::new({
                        let git = git.clone();
                        move |worktree| {
                            // A pull request's files have no Git folder, and Git would look for one
                            // further up. None of them is ignored.
                            if !worktree.join(".git").exists() {
                                return files_below(worktree);
                            }
                            project_files(worktree, |folder| {
                                Ok(
                                    model::GitBackend::files(&*git, folder, model::Trust::Trusted)?
                                        .files,
                                )
                            })
                        }
                    }),
                });
            }
            Err(error) => eprintln!("Tarkka can't run plugins: {error:#}"),
        }
    }
    let language_servers = Arc::new(language_servers);
    Startup {
        projects: Box::new(move |_| Projects::new(git)),
        paths,
        recent: recent.map(|file| Arc::new(file) as Arc<dyn RecentBackend>),
        config: config.map(|folder| Arc::new(folder) as Arc<dyn ConfigBackend>),
        language_servers: language_servers.clone(),
        pty: Some(Arc::new(pty::Shells::default())),
        updates: update::find(),
        forge: Some(Arc::new(github::GitHub::from_env())),
        settings: Box::new(move |cx| crate::cache_folder::init(language_servers, cx)),
    }
}

/// The files of `worktree`, those of its submodules among them, those Git ignores left out, given
/// those Git lists in a repository's folder. A language server starts only in a repository the
/// user trusts.
#[cfg(not(feature = "demo"))]
fn project_files(
    worktree: &Path,
    listed: impl Fn(&Path) -> anyhow::Result<Vec<PathBuf>>,
) -> anyhow::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for file in listed(&worktree.join(&folder))? {
            let file = folder.join(file);
            // Git lists a submodule as one entry, its folder. A link isn't one, and could lead
            // round in circles, or to another repository.
            let at = worktree.join(&file);
            let is_folder = std::fs::symlink_metadata(&at).is_ok_and(|found| found.is_dir());
            if is_folder && at.join(".git").exists() {
                folders.push(file);
            } else {
                files.push(file);
            }
        }
    }
    Ok(files)
}

/// Every file below `folder`, with a link as one rather than what it leads to.
#[cfg(not(feature = "demo"))]
fn files_below(folder: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(at) = folders.pop() {
        for entry in std::fs::read_dir(folder.join(&at))? {
            let entry = entry?;
            let path = at.join(entry.file_name());
            match entry.file_type()?.is_dir() {
                true => folders.push(path),
                false => files.push(path),
            }
        }
    }
    Ok(files)
}

/// The sample projects, with settings kept in memory until the app closes, remembering nothing
/// for the next launch, and no terminal. A browser tab has no `git` command, config folder or
/// shell. A demo shouldn't read or change the real config, which mocks would otherwise save their
/// settings into, and its sample worktrees have no folder on disk for a shell to start in.
#[cfg(feature = "demo")]
pub fn startup() -> Startup {
    Startup {
        projects: Box::new(model::fixtures::projects),
        paths: Vec::new(),
        recent: None,
        config: Some(Arc::new(sample_config())),
        language_servers: Arc::new(model::fixtures::FakeLanguageServers),
        pty: None,
        updates: None,
        forge: Some(Arc::new(model::fixtures::FakeForge::default())),
        settings: Box::new(|_| {}),
    }
}

/// Empty settings, trusting the sample repositories so their servers start.
#[cfg(feature = "demo")]
fn sample_config() -> model::fixtures::FakeConfig {
    let config = model::fixtures::FakeConfig::default();
    config.edit_trusted(&model::fixtures::trusted().to_text());
    config
}

#[cfg(all(test, not(feature = "demo")))]
mod tests;
