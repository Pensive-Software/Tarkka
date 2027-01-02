//! How each server runs, and what it may reach when that's in a sandbox.
//!
//! A server starts only in a trusted repository. In one of its worktrees it runs as it would from
//! the user's editor, with their environment, Cargo home and target folder. Its Cargo is only told
//! to show its progress, as [`crate::cargo_progress`] says.
//!
//! A pull request can change the repository's build scripts, proc macros, `rust-toolchain.toml` or
//! `.cargo/config.toml`, and rust-analyzer runs those. So unless the user trusts everyone who can
//! open one, a server that analyzes a checkout of one can read only that and its own install, can
//! change only folders of its own, and reaches no network.
//!
//! rust-analyzer can also read the Rust toolchains, but not change them. Its Cargo home is a
//! folder of its own for each checkout, with a registry of its own, so it reads none of the
//! user's credentials, and of the user's Cargo settings only those above the checkout with no
//! secret in them, which Cargo reads wherever its home is, and a pull request can't plant code in a
//! crate the user's own builds compile, or another repository's do. It builds into a target folder
//! of its own for each checkout, for the same reason, and its lockfile is a copy there too.
//!
//! Tarkka itself writes in folders a sandbox may change only by moving a file it made elsewhere
//! into place, and reads from them nothing it would follow a link in, so a link a sandbox plants
//! can't lead Tarkka to a file of the user's.
//!
//! tsgo can also read the packages installed in the user's worktree, when they're those the pull
//! request needs, as [`crate::packages`] says.
//!
//! rust-analyzer may reach the internet, to download the crates a workspace needs, as it does again
//! when a pull request adds one. So a pull request's code could send what's in the checkout
//! somewhere, but nothing else of the user's.

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

use anyhow::{Context as _, Result};
use model::Workspace;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use sandbox::{
    Command, Policy,
    folders::{forget, prune, read_file_itself, record, repository},
    link_folder, own_folder, path_key, place_file,
};

use crate::{
    cargo_config,
    cargo_progress::{self, CargoProgress},
    servers::{ServerCommand, ServerKind},
};

/// Holds a folder for each repository, and for each checkout of a pull request, which has no Git
/// folder to share one by, in the folder of a server's sandboxes.
const REPOSITORIES: &str = "repositories";
/// Holds a target folder for each checkout there.
const TARGETS: &str = "targets";
const LOCKFILE: &str = "Cargo.lock";

/// Changes to a sandboxed program's environment: a value to set, or `None` to remove.
type Env = Vec<(String, Option<OsString>)>;

/// A server's command, and what Tarkka keeps for it while it runs.
pub(crate) struct Launch {
    pub(crate) command: Command,
    /// The copy of the worktree's lockfile it reads, if it has one.
    pub(crate) lockfile: Option<Lockfile>,
    /// Tells how far along the Cargo it runs is, for rust-analyzer.
    pub(crate) cargo: Option<CargoProgress>,
}

/// How to start `kind` for `workspace` from `command`. `folder` is where servers are installed,
/// which holds the folders each sandbox has of its own, and `packages` the folders of packages it
/// may read too.
pub(crate) fn launch(
    kind: ServerKind,
    workspace: Workspace<'_>,
    command: &ServerCommand,
    folder: &Path,
    packages: Vec<PathBuf>,
) -> Result<Launch> {
    let worktree = workspace.folder;
    let state = plugin::cache::sandbox(folder);
    let own = state.join(kind.program());
    let repository = repository(worktree);
    // A large folder takes a while to remove, which the server needn't wait for.
    let clean_later = |unused: Option<[PathBuf; 2]>| {
        let own = own.clone();
        thread::Builder::new()
            .name(format!("{} sandbox cleanup", kind.program()))
            .spawn(move || clean(&own, unused))
            .ok();
    };
    if !workspace.sandboxed {
        clean_later(Some([repository, worktree.to_path_buf()]));
        let mut unconfined = Command::unconfined(&command.program);
        unconfined.args(&command.args).current_dir(worktree);
        let mut cargo = None;
        if kind == ServerKind::RustAnalyzer {
            for (key, value) in cargo_progress::ENV {
                unconfined.env(key, value);
            }
            cargo = user_folder("CARGO_HOME", ".cargo")
                .map(|home| CargoProgress::new(worktree.join(LOCKFILE), home));
        }
        return Ok(Launch {
            command: unconfined,
            lockfile: None,
            cargo,
        });
    }
    let shared = record(&own.join(REPOSITORIES), &repository)?;
    clean_later(None);
    let mut policy = Policy {
        name: sandbox_name(kind, &repository),
        read: [
            vec![worktree.to_path_buf(), command.folder.clone()],
            packages,
        ]
        .concat(),
        write: Vec::new(),
        state: Some(state),
        network: false,
        listen: false,
    };
    let mut env = Env::new();
    let (mut lockfile, mut cargo) = (None, None);
    let mut hidden = Vec::new();
    if kind == ServerKind::RustAnalyzer {
        let (copy, progress) = rust(worktree, &own, &shared, &mut policy, &mut env)?;
        (lockfile, cargo) = (Some(copy), Some(progress));
        hidden = cargo_settings(worktree, &mut policy)?;
        #[cfg(windows)]
        {
            crate::cargo_members::name_each(worktree)?;
            msvc(&mut policy, &mut env);
        }
    }
    let mut sandboxed = Command::new(&command.program, policy);
    for path in hidden {
        sandboxed.hide(path);
    }
    sandboxed
        .args(&command.args)
        .current_dir(worktree)
        .temp(shared.join("temp"));
    for (key, value) in env {
        match value {
            Some(value) => sandboxed.env(key, value),
            None => sandboxed.env_remove(key),
        };
    }
    Ok(Launch {
        command: sandboxed,
        lockfile,
        cargo,
    })
}

/// What the sandbox of `kind` is called for `repository`. On Windows, programs in sandboxes of one
/// name can take each other over, so another repository's build scripts, which could then read
/// this one's files, are in one of another name.
pub(crate) fn sandbox_name(kind: ServerKind, repository: &Path) -> String {
    format!("{}.{}", kind.program(), path_key(repository))
}

/// Lets rust-analyzer, with its folders in `own`, and those for the repository in `shared`, run
/// Cargo for `worktree`: rustup's toolchains, and a Cargo home, target folder and lockfile of its
/// own. Gives the copy of the lockfile, and what tells how far along Cargo is.
fn rust(
    worktree: &Path,
    own: &Path,
    shared: &Path,
    policy: &mut Policy,
    env: &mut Env,
) -> Result<(Lockfile, CargoProgress)> {
    // Not every repository's, so what one pull request's build script plants there, such as a
    // `rustc-wrapper` in its `config.toml`, can't reach another repository.
    let home = shared.join("cargo-home");
    own_folder(&home)?;
    // rustup's proxies, so `cargo` and `rustc` follow the worktree's `rust-toolchain.toml`.
    if let Some(bin) = user_folder("CARGO_HOME", ".cargo")
        .map(|cargo| cargo.join("bin"))
        .filter(|bin| bin.is_dir())
    {
        link_folder(&home.join("bin"), &bin)?;
        policy.read.push(bin);
    }
    if let Some(rustup) = user_folder("RUSTUP_HOME", ".rustup") {
        policy.read.push(rustup.clone());
        env.push(("RUSTUP_HOME".into(), Some(rustup.into())));
    }
    let targets = own.join(TARGETS);
    let target = record(&targets, worktree)?;
    let lockfile = Lockfile::new(
        worktree,
        target.join(LOCKFILE),
        targets.join(format!("{}.lock", path_key(worktree))),
    )?;
    env.push(("CARGO_HOME".into(), Some(home.clone().into())));
    env.push(("CARGO_TARGET_DIR".into(), Some(target.clone().into())));
    env.push((
        "CARGO_RESOLVER_LOCKFILE_PATH".into(),
        Some(lockfile.copy.clone().into()),
    ));
    // A wrapper, such as a compiler cache, would share what's built with the user's own builds,
    // and couldn't reach its cache from the sandbox anyway. Empty, these turn off one that Cargo
    // settings above the worktree, such as the user's own, set too.
    for wrapper in ["RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"] {
        env.push((wrapper.into(), Some(OsString::new())));
    }
    for wrapper in [
        "CARGO_BUILD_RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    ] {
        env.push((wrapper.into(), None));
    }
    for (key, value) in cargo_progress::ENV {
        env.push((key.into(), Some(value.into())));
    }
    let progress = CargoProgress::new(lockfile.copy.clone(), home.clone());
    policy.write.extend([home, target]);
    policy.network = true;
    Ok((lockfile, progress))
}

/// The user's folder that the variable `key` names, or else the one called `default` in their home.
fn user_folder(key: &str, default: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| Some(env::home_dir()?.join(default)))
}

/// Lets rust-analyzer read the Cargo settings above `worktree`, such as the user's own
/// `~/.cargo/config.toml`, as Cargo stops at one it can see but not read, unless one may hold a
/// secret. Gives those that may, to keep it from seeing. On Linux, where it can't be kept from
/// seeing one, rust-analyzer doesn't start while one may.
fn cargo_settings(worktree: &Path, policy: &mut Policy) -> Result<Vec<PathBuf>> {
    let above = cargo_config::above(worktree);
    #[cfg(target_os = "linux")]
    if let Some(secret) = above.secret.first() {
        anyhow::bail!(
            "rust-analyzer would stop at {}, which Cargo reads for every project in {}, but which \
             Tarkka keeps from it, as `{}` in it may be a secret a pull request's build script \
             could read. Moving secrets to Cargo's credentials.toml, or to environment \
             variables, lets it start.",
            secret.path.display(),
            secret
                .path
                .parent()
                .and_then(Path::parent)
                .unwrap_or(Path::new("/"))
                .display(),
            secret.why
        );
    }
    policy.read.extend(above.readable);
    Ok(above.secret.into_iter().map(|secret| secret.path).collect())
}

/// Removes what's left in `own`, a server's folders, of repositories and worktrees that are
/// gone, and of earlier versions' folders. So are those of `unused`, a repository and its worktree
/// whose server needs no sandbox, as each had when every server was in one.
fn clean(own: &Path, unused: Option<[PathBuf; 2]>) {
    if let Some([repository, worktree]) = unused {
        forget(&own.join(REPOSITORIES), &repository);
        forget(&own.join(TARGETS), &worktree);
    }
    // Every repository shared these before they had their own.
    for old in ["cargo-home", "temp"] {
        fs::remove_dir_all(own.join(old)).ok();
    }
    for folders in [REPOSITORIES, TARGETS] {
        prune(&own.join(folders));
    }
}

/// The copy of a worktree's `Cargo.lock` that Cargo uses in its place.
///
/// Cargo writes a workspace's lockfile when it resolves one without it, as for a library, which
/// it can't do in the worktree, so rust-analyzer would fall back to no dependencies, and no proc
/// macros. From Rust 1.97, Cargo takes `CARGO_RESOLVER_LOCKFILE_PATH` to keep it elsewhere.
pub(crate) struct Lockfile {
    /// The worktree's.
    source: PathBuf,
    /// In a folder the sandbox may change.
    copy: PathBuf,
    /// Where the copy is written before it's moved into place, in a folder the sandbox can't
    /// change, so Tarkka never writes through a link the sandbox put at `copy`.
    staging: PathBuf,
    /// What was last copied from the worktree's, if anything.
    copied: Mutex<Option<Vec<u8>>>,
}

impl Lockfile {
    /// The copy at `copy` of `worktree`'s lockfile, copied again from it through `staging`.
    /// Without one, the copy Cargo last wrote is kept.
    pub(crate) fn new(worktree: &Path, copy: PathBuf, staging: PathBuf) -> Result<Self> {
        for folder in [copy.parent(), staging.parent()].into_iter().flatten() {
            fs::create_dir_all(folder)
                .with_context(|| format!("Couldn't make {}", folder.display()))?;
        }
        let lockfile = Self {
            source: worktree.join(LOCKFILE),
            copy,
            staging,
            copied: Mutex::new(None),
        };
        lockfile.refresh()?;
        Ok(lockfile)
    }

    /// Copies the worktree's lockfile again, if it changed since it was last copied, so the copy
    /// follows a pull request that changes it. Says whether it did.
    ///
    /// A lockfile that's a link isn't copied, as a pull request could make it one to a file of the
    /// user's, such as a key, which the copy would put where the sandbox can read it.
    pub(crate) fn refresh(&self) -> Result<bool> {
        let mut copied = self
            .copied
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(locked) = read_file_itself(&self.source) else {
            return Ok(false);
        };
        if copied.as_ref() == Some(&locked) {
            return Ok(false);
        }
        fs::write(&self.staging, &locked)
            .with_context(|| format!("Couldn't write {}", self.staging.display()))?;
        if let Some(folder) = self.copy.parent() {
            own_folder(folder)?;
        }
        // A folder a sandbox put in its place would keep it from being replaced.
        if fs::symlink_metadata(&self.copy).is_ok_and(|found| found.is_dir()) {
            fs::remove_dir_all(&self.copy).ok();
        }
        // Replaces whatever is at the copy, a link included, rather than following it.
        place_file(&self.staging, &self.copy)?;
        *copied = Some(locked);
        Ok(true)
    }

    /// Tells `changed` when the worktree's lockfile may have changed, until the watch is dropped.
    pub(crate) fn watch(&self, changed: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
        let folder = self.source.parent()?;
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let lockfile =
                |path: &PathBuf| path.file_name().is_some_and(|name| name == "Cargo.lock");
            let relevant = match event {
                Ok(event) => {
                    !matches!(event.kind, EventKind::Access(_)) && event.paths.iter().any(lockfile)
                }
                // It may have missed it.
                Err(_) => true,
            };
            if relevant {
                changed();
            }
        })
        .ok()?;
        watcher.watch(folder, RecursiveMode::NonRecursive).ok()?;
        Some(watcher)
    }
}

/// Tells Cargo and rustc where Visual Studio's linker and libraries are, which they can't find
/// from in a sandbox, since they ask a service for it that an AppContainer can't reach. Without
/// it, rustc falls back to whichever `link.exe` is first on the path, which may be another
/// program's.
#[cfg(windows)]
fn msvc(policy: &mut Policy, env: &mut Env) {
    let target = if cfg!(target_arch = "aarch64") {
        "aarch64-pc-windows-msvc"
    } else {
        "x86_64-pc-windows-msvc"
    };
    let Some(linker) = find_msvc_tools::find_tool(target, "link.exe") else {
        return;
    };
    let variable = format!(
        "CARGO_TARGET_{}_LINKER",
        target.to_uppercase().replace('-', "_")
    );
    env.push((variable, Some(linker.path().into())));
    // Visual Studio's own folder, which cc trusts the environment for C compilers in.
    if let Some(vc) = linker
        .path()
        .ancestors()
        .find(|folder| folder.file_name().is_some_and(|name| name == "VC"))
    {
        let mut folder = vc.as_os_str().to_owned();
        folder.push("\\");
        env.push(("VCINSTALLDIR".into(), Some(folder)));
        if let Some(install) = vc.parent() {
            policy.read.push(install.to_path_buf());
        }
    }
    let compiler = find_msvc_tools::find_tool(target, "cl.exe");
    for (key, value) in compiler.iter().flat_map(|tool| tool.env()) {
        let key = key.to_string_lossy();
        if key.eq_ignore_ascii_case("LIB") || key.eq_ignore_ascii_case("INCLUDE") {
            policy.read.extend(env::split_paths(value));
        }
        env.push((key.into_owned(), Some(value.clone())));
    }
}
