//! What each server may reach in its sandbox.
//!
//! A server starts only in a trusted repository, but a pull request under review can change its
//! build scripts, proc macros, `rust-toolchain.toml` or `.cargo/config.toml`, and rust-analyzer
//! runs those. So every server can read only the worktree and its own install, can change only
//! folders of its own, and reaches no network.
//!
//! rust-analyzer can also read the Rust toolchains, but not change them. Its Cargo home is a
//! folder of its own for each repository, with a registry of its own, so it reads none of the
//! user's credentials, and of the user's Cargo settings only those above the worktree with no
//! secret in them, which Cargo reads wherever its home is, and a pull request can't plant code in a crate the user's
//! own builds compile, or another repository's do. It builds into a target folder of its own for
//! each worktree, for the same reason, and its lockfile is a copy there too.
//!
//! Tarkka itself writes in folders a sandbox may change only by moving a file it made elsewhere
//! into place, and reads from them nothing it would follow a link in, so a link a sandbox plants
//! can't lead Tarkka to a file of the user's.
//!
//! It may reach the internet, to download the crates a workspace needs, as it does again when a
//! pull request adds one. So a pull request's code could send what's in the worktree somewhere,
//! files Git ignores included, but nothing else of the user's.

use std::{
    env,
    ffi::OsString,
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

use anyhow::{Context as _, Result};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use plugin::SANDBOX;
use sandbox::{Command, Policy, link_folder, own_folder, path_key, place_file};

use crate::{
    cargo_config,
    servers::{ServerCommand, ServerKind},
};

/// Changes to a sandboxed program's environment: a value to set, or `None` to remove.
type Env = Vec<(String, Option<OsString>)>;

/// A server's sandboxed command, and the copy of the worktree's lockfile it reads, if it has one.
pub(crate) struct Sandboxed {
    pub(crate) command: Command,
    pub(crate) lockfile: Option<Lockfile>,
}

/// The sandboxed command that starts `kind` for `worktree`, from `command`. `folder` is where
/// servers are installed, which holds the folders each sandbox has of its own.
pub(crate) fn command(
    kind: ServerKind,
    worktree: &Path,
    command: &ServerCommand,
    folder: &Path,
) -> Result<Sandboxed> {
    let state = folder.join(SANDBOX);
    let own = state.join(kind.program());
    let repositories = own.join("repositories");
    let repository = repository(worktree);
    let shared = record(&repositories, &repository)?;
    let cleaned = own.clone();
    // A large folder takes a while to remove, which the server needn't wait for.
    thread::Builder::new()
        .name(format!("{} sandbox cleanup", kind.program()))
        .spawn(move || clean(&cleaned))
        .ok();
    let mut policy = Policy {
        name: kind.program().into(),
        read: vec![worktree.to_path_buf(), command.folder.clone()],
        write: Vec::new(),
        state: Some(state),
        network: false,
    };
    let mut env = Env::new();
    let mut lockfile = None;
    let mut hidden = Vec::new();
    if kind == ServerKind::RustAnalyzer {
        lockfile = Some(rust(worktree, &own, &shared, &mut policy, &mut env)?);
        hidden = cargo_settings(worktree, &mut policy)?;
        #[cfg(windows)]
        msvc(&mut policy, &mut env);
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
    Ok(Sandboxed {
        command: sandboxed,
        lockfile,
    })
}

/// Lets rust-analyzer, with its folders in `own`, and those for the repository in `shared`, run
/// Cargo for `worktree`: rustup's toolchains, and a Cargo home, target folder and lockfile of its
/// own. Gives the copy of the lockfile.
fn rust(
    worktree: &Path,
    own: &Path,
    shared: &Path,
    policy: &mut Policy,
    env: &mut Env,
) -> Result<Lockfile> {
    let user_home = env::home_dir();
    let from_env = |key: &str, default: &str| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| user_home.as_ref().map(|home| home.join(default)))
    };
    // Not every repository's, so what one pull request's build script plants there, such as a
    // `rustc-wrapper` in its `config.toml`, can't reach another repository.
    let home = shared.join("cargo-home");
    own_folder(&home)?;
    // rustup's proxies, so `cargo` and `rustc` follow the worktree's `rust-toolchain.toml`.
    if let Some(bin) = from_env("CARGO_HOME", ".cargo")
        .map(|cargo| cargo.join("bin"))
        .filter(|bin| bin.is_dir())
    {
        link_folder(&home.join("bin"), &bin)?;
        policy.read.push(bin);
    }
    if let Some(rustup) = from_env("RUSTUP_HOME", ".rustup") {
        policy.read.push(rustup.clone());
        env.push(("RUSTUP_HOME".into(), Some(rustup.into())));
    }
    let targets = own.join("targets");
    let target = record(&targets, worktree)?;
    let lockfile = Lockfile::new(
        worktree,
        target.join("Cargo.lock"),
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
    policy.write.extend([home, target]);
    policy.network = true;
    Ok(lockfile)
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

/// What ends the name of the file beside each of a sandbox's folders for a repository or
/// worktree, which names it. It's beside the folder rather than in it, where the sandbox could
/// change it.
pub(crate) const RECORD: &str = "of";

/// The folder in `folders` for `of`, a repository or worktree, which it makes, with a record
/// beside it of what it's for, so it can be removed once that's gone.
fn record(folders: &Path, of: &Path) -> Result<PathBuf> {
    let key = path_key(of);
    let folder = folders.join(&key);
    own_folder(&folder)?;
    if let Some(path) = of.to_str() {
        let record = folders.join(format!("{key}.{RECORD}"));
        fs::write(&record, path).with_context(|| format!("Couldn't write {}", record.display()))?;
    }
    Ok(folder)
}

/// The repository `worktree` is a worktree of, which names the folders its worktrees share: its
/// Git folder, which every worktree of it shares, or the worktree itself when it has none.
fn repository(worktree: &Path) -> PathBuf {
    let dot_git = worktree.join(".git");
    let common = if dot_git.is_dir() {
        Some(dot_git)
    } else {
        // A linked worktree's `.git` is a file that names its folder in the repository's, which
        // names the repository's.
        fs::read_to_string(&dot_git).ok().and_then(|text| {
            let own = worktree.join(text.strip_prefix("gitdir:")?.trim());
            let common = fs::read_to_string(own.join("commondir")).ok()?;
            Some(own.join(common.trim()))
        })
    };
    let common = common.unwrap_or_else(|| worktree.to_path_buf());
    fs::canonicalize(&common).unwrap_or(common)
}

/// Removes what's left in `own`, a server's folders, of repositories and worktrees that are
/// gone, as a pull request's worktree is once it's reviewed, and of earlier versions' folders.
fn clean(own: &Path) {
    // Every repository shared these before they had their own.
    for old in ["cargo-home", "temp"] {
        fs::remove_dir_all(own.join(old)).ok();
    }
    for folders in ["repositories", "targets"] {
        prune(&own.join(folders));
    }
}

/// Removes each folder in `folders` whose record names a repository or worktree that's gone,
/// with its record and what else beside it starts with its name. One without a record is kept.
pub(crate) fn prune(folders: &Path) {
    let Ok(entries) = fs::read_dir(folders) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let record = folders.join(format!("{name}.{RECORD}"));
        // Earlier versions kept it in the folder, where the worst a sandbox can do with it is
        // have its own folder removed.
        let of = fs::read_to_string(&record).ok().or_else(|| {
            let old = read_file_itself(&entry.path().join("worktree"))?;
            String::from_utf8(old).ok()
        });
        let Some(of) = of else {
            continue;
        };
        if gone(Path::new(&of)) {
            fs::remove_dir_all(entry.path()).ok();
            fs::remove_file(folders.join(format!("{name}.lock"))).ok();
            fs::remove_file(record).ok();
        }
    }
}

/// Whether nothing is at `path`, as far as can be told. One on a drive or share that isn't there
/// now, as when it's unplugged, may come back.
fn gone(path: &Path) -> bool {
    let root = path.ancestors().last().unwrap_or(path);
    matches!(path.try_exists(), Ok(false)) && matches!(root.try_exists(), Ok(true))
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
            source: worktree.join("Cargo.lock"),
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

/// The bytes of the file at `path`, unless it's a link, which isn't followed, or not a file.
fn read_file_itself(path: &Path) -> Option<Vec<u8>> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
    // FILE_FLAG_OPEN_REPARSE_POINT, which opens a link rather than what it leads to.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
    let mut file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(bytes)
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
