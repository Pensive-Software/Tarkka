//! What each server may reach in its sandbox.
//!
//! A server starts only in a trusted repository, but a pull request under review can change its
//! build scripts, proc macros, `rust-toolchain.toml` or `.cargo/config.toml`, and rust-analyzer
//! runs those. So every server can read only the worktree and its own install, can change only
//! folders of its own, and reaches no network.
//!
//! rust-analyzer can also read the Rust toolchains, but not change them. Its Cargo home is a
//! folder of its own, with a registry of its own, so it reads none of the user's Cargo settings or
//! credentials, and a pull request can't plant code in a crate the user's own builds compile. It
//! builds into a target folder of its own for each worktree, for the same reason, and its lockfile
//! is a copy there too.
//!
//! It may reach the internet, to download the crates a workspace needs, as it does again when a
//! pull request adds one. So a pull request's code could send what's in the worktree somewhere,
//! files Git ignores included, but nothing else of the user's.

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

use anyhow::{Context as _, Result};
use plugin::SANDBOX;
use sandbox::{Command, Policy, link_folder, path_key};

use crate::servers::{ServerCommand, ServerKind};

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
    let mut policy = Policy {
        name: kind.program().into(),
        read: vec![worktree.to_path_buf(), command.folder.clone()],
        write: Vec::new(),
        state: Some(state),
        network: false,
    };
    let mut env = Env::new();
    let mut lockfile = None;
    if kind == ServerKind::RustAnalyzer {
        lockfile = Some(rust(worktree, &own, &mut policy, &mut env)?);
        #[cfg(windows)]
        msvc(&mut policy, &mut env);
    }
    let mut sandboxed = Command::new(&command.program, policy);
    sandboxed
        .args(&command.args)
        .current_dir(worktree)
        .temp(own.join("temp"));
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

/// Lets rust-analyzer, with its folders in `own`, run Cargo for `worktree`: rustup's toolchains,
/// and a Cargo home, target folder and lockfile of its own. Gives the copy of the lockfile.
fn rust(worktree: &Path, own: &Path, policy: &mut Policy, env: &mut Env) -> Result<Lockfile> {
    let user_home = env::home_dir();
    let from_env = |key: &str, default: &str| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| user_home.as_ref().map(|home| home.join(default)))
    };
    let home = own.join("cargo-home");
    // Its registry and git checkouts are its own, so only sandboxes ever change them. Earlier
    // versions linked them to the user's.
    for kept in ["registry", "git"] {
        let path = home.join(kept);
        if fs::read_link(&path).is_ok() {
            fs::remove_dir(&path).ok();
        }
    }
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
    // A large target folder takes a while to remove, which the server needn't wait for.
    let pruned = targets.clone();
    thread::Builder::new()
        .name("rust-analyzer target cleanup".into())
        .spawn(move || prune_targets(&pruned))
        .ok();
    let target = targets.join(path_key(worktree));
    let lockfile = Lockfile::new(worktree, target.join("Cargo.lock"))?;
    // So the folder can be removed once the worktree's gone.
    if let Some(path) = worktree.to_str() {
        fs::write(target.join(TARGET_OF), path)
            .with_context(|| format!("Couldn't write {}", target.display()))?;
    }
    env.push(("CARGO_HOME".into(), Some(home.clone().into())));
    env.push(("CARGO_TARGET_DIR".into(), Some(target.clone().into())));
    env.push((
        "CARGO_RESOLVER_LOCKFILE_PATH".into(),
        Some(lockfile.copy.clone().into()),
    ));
    // A wrapper, such as a compiler cache, would share what's built with the user's own builds.
    for wrapper in [
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_RUSTC_WRAPPER",
    ] {
        env.push((wrapper.into(), None));
    }
    policy.write.extend([home, target]);
    policy.network = true;
    Ok(lockfile)
}

/// The file in each of rust-analyzer's target folders that names the worktree it builds.
pub(crate) const TARGET_OF: &str = "worktree";

/// Removes each target folder in `targets` whose worktree is gone, as when a pull request's
/// worktree is removed once it's reviewed. One that doesn't name its worktree is kept.
pub(crate) fn prune_targets(targets: &Path) {
    let Ok(folders) = fs::read_dir(targets) else {
        return;
    };
    for folder in folders.flatten() {
        let folder = folder.path();
        let Ok(worktree) = fs::read_to_string(folder.join(TARGET_OF)) else {
            continue;
        };
        if !Path::new(&worktree).exists() {
            fs::remove_dir_all(&folder).ok();
        }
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
    copy: PathBuf,
    /// What was last copied from the worktree's, if anything.
    copied: Mutex<Option<Vec<u8>>>,
}

impl Lockfile {
    /// The copy at `copy` of `worktree`'s lockfile, copied again from it. Without one, the copy
    /// Cargo last wrote is kept.
    pub(crate) fn new(worktree: &Path, copy: PathBuf) -> Result<Self> {
        if let Some(folder) = copy.parent() {
            fs::create_dir_all(folder)
                .with_context(|| format!("Couldn't make {}", folder.display()))?;
        }
        let lockfile = Self {
            source: worktree.join("Cargo.lock"),
            copy,
            copied: Mutex::new(None),
        };
        lockfile.refresh()?;
        Ok(lockfile)
    }

    /// Copies the worktree's lockfile again, if it changed since it was last copied, so the copy
    /// follows a pull request that changes it. Says whether it did.
    pub(crate) fn refresh(&self) -> Result<bool> {
        let Ok(locked) = fs::read(&self.source) else {
            return Ok(false);
        };
        let mut copied = self
            .copied
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if copied.as_ref() == Some(&locked) {
            return Ok(false);
        }
        fs::write(&self.copy, &locked)
            .with_context(|| format!("Couldn't write {}", self.copy.display()))?;
        *copied = Some(locked);
        Ok(true)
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
