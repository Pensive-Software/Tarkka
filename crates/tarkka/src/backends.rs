//! The Git, config, language server and terminal backends Tarkka starts with: the real ones on the
//! desktop, and the sample ones in the browser and in a demo build.

use std::{path::PathBuf, sync::Arc};

use gpui::App;

use model::{ConfigBackend, LanguageServerBackend, Notice, Projects, PtyBackend, RecentBackend};
#[cfg(not(any(target_family = "wasm", feature = "demo")))]
use model::{GitProblem, Origin, Platform};

/// What the app opens with.
pub struct Startup {
    pub projects: Box<dyn FnOnce(&mut App) -> Projects>,
    /// Repositories to open on top of the ones `projects` already has, before those remembered.
    pub paths: Vec<PathBuf>,
    /// Remembers the projects opened between launches. Without one, launch opens only `paths`.
    pub recent: Option<Arc<dyn RecentBackend>>,
    /// Where settings and themes are read and saved. Without one, every setting keeps its default.
    pub config: Option<Arc<dyn ConfigBackend>>,
    /// Starts the servers that analyze open files.
    pub language_servers: Arc<dyn LanguageServerBackend>,
    /// Runs the user's shell in a terminal. Without one, Tarkka offers no terminal.
    pub pty: Option<Arc<dyn PtyBackend>>,
    /// Declares the settings the backends read, and keeps the backends following them. The app
    /// calls it before loading the settings file.
    pub settings: Box<dyn FnOnce(&mut App)>,
    /// Looks for problems with this machine, such as a missing Git, and describes each. It
    /// blocks, so the app runs it off the UI thread.
    pub check: Box<dyn FnOnce() -> Vec<Notice> + Send>,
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
    let recent = config::RecentFile::find();
    if recent.is_none() {
        eprintln!("Couldn't find a home folder, so Tarkka won't remember the projects opened");
    }
    let git = Arc::new(git::GitCli::from_env());
    let language_servers = Arc::new(lsp::LanguageServers::default());
    let plugin_problems = match (config.as_ref(), lsp::PluginHost::this_executable()) {
        (Some(config), Ok(host)) => language_servers.load_plugins(&config.plugins_dir(), host),
        (Some(_), Err(error)) => vec![error],
        (None, _) => Vec::new(),
    };
    Startup {
        projects: Box::new({
            let git = git.clone();
            move |_| Projects::new(git)
        }),
        paths,
        recent: recent.map(|file| Arc::new(file) as Arc<dyn RecentBackend>),
        config: config.map(|folder| Arc::new(folder) as Arc<dyn ConfigBackend>),
        language_servers: language_servers.clone(),
        pty: Some(Arc::new(pty::Shells::default())),
        settings: Box::new(move |cx| crate::cache_folder::init(language_servers, cx)),
        check: Box::new(move || {
            let mut notices = problems(git.installed());
            notices.extend(plugin_problems.iter().map(|problem| {
                Notice::failed("A plugin couldn't be loaded", Origin::Language, problem)
            }));
            notices
        }),
    }
}

/// An error for a Git Tarkka can't use, with this platform's instructions.
#[cfg(not(any(target_family = "wasm", feature = "demo")))]
fn problems(found: Result<git::Git, GitProblem>) -> Vec<Notice> {
    let problem = found.err();
    problem
        .map(|problem| problem.notice(Platform::CURRENT))
        .into_iter()
        .collect()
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
        settings: Box::new(|_| {}),
        check: Box::new(Vec::new),
    }
}

/// Empty settings, trusting the sample repositories so their servers start.
#[cfg(feature = "demo")]
fn sample_config() -> model::fixtures::FakeConfig {
    let config = model::fixtures::FakeConfig::default();
    config.edit_trusted(&model::fixtures::trusted().to_text());
    config
}
