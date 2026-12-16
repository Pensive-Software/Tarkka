//! What each server may reach in its sandbox.
//!
//! A server starts only in a trusted repository, but a pull request under review can change its
//! build scripts, proc macros, `rust-toolchain.toml` or `.cargo/config.toml`, and rust-analyzer
//! runs those. So every server can read only the worktree and its own install, can change only
//! folders of its own, and reaches no network.
//!
//! rust-analyzer can also read the Rust toolchains and the crates Cargo has downloaded, but can't
//! change them, so a pull request can't plant code in a crate the user's own builds compile. It
//! builds into a target folder of its own for each worktree, for the same reason, and its Cargo
//! home is a folder of its own that links to the downloaded crates, so it reads none of the
//! user's Cargo settings or credentials. Its lockfile is a copy in its target folder too. With no
//! network, Cargo works offline: a repository's crates must be downloaded already, by a build of
//! the user's own.

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result};
use plugin::SANDBOX;
use sandbox::{Command, Policy, link_folder, path_key};

use crate::servers::{ServerCommand, ServerKind};

/// The sandboxed command that starts `kind` for `worktree`, from `command`. `folder` is where
/// servers are installed, which holds the folders each sandbox has of its own.
pub(crate) fn command(
    kind: ServerKind,
    worktree: &Path,
    command: &ServerCommand,
    folder: &Path,
) -> Result<Command> {
    let state = folder.join(SANDBOX);
    let own = state.join(kind.program());
    let mut policy = Policy {
        name: kind.program().into(),
        read: vec![worktree.to_path_buf(), command.folder.clone()],
        write: Vec::new(),
        state: Some(state.clone()),
    };
    let mut env = Vec::new();
    if kind == ServerKind::RustAnalyzer {
        rust(worktree, &own, &mut policy, &mut env)?;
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
    Ok(sandboxed)
}

/// Lets rust-analyzer's Cargo read the toolchains and downloaded crates, and build into folders
/// of its own in `own`.
fn rust(
    worktree: &Path,
    own: &Path,
    policy: &mut Policy,
    env: &mut Vec<(String, Option<OsString>)>,
) -> Result<()> {
    let home = env::home_dir();
    let from_env = |key: &str, default: &str| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| home.as_ref().map(|home| home.join(default)))
    };
    let cargo_home = own.join("cargo-home");
    policy.write.push(cargo_home.clone());
    if let Some(cargo) = from_env("CARGO_HOME", ".cargo") {
        // Not the folder itself, which holds the user's settings and credentials.
        for shared in ["bin", "registry", "git"] {
            let path = cargo.join(shared);
            if path.is_dir() {
                link_folder(&cargo_home.join(shared), &path)?;
                policy.read.push(path);
            }
        }
    }
    if let Some(rustup) = from_env("RUSTUP_HOME", ".rustup") {
        policy.read.push(rustup.clone());
        env.push(("RUSTUP_HOME".into(), Some(rustup.into())));
    }
    let target = own.join("targets").join(path_key(worktree));
    let lockfile = target.join("Cargo.lock");
    seed_lockfile(worktree, &lockfile)?;
    policy.write.push(target.clone());
    env.push(("CARGO_HOME".into(), Some(cargo_home.into())));
    env.push(("CARGO_RESOLVER_LOCKFILE_PATH".into(), Some(lockfile.into())));
    env.push(("CARGO_TARGET_DIR".into(), Some(target.into())));
    env.push(("CARGO_NET_OFFLINE".into(), Some("true".into())));
    // A wrapper, such as a compiler cache, would share what rust-analyzer builds with the user's
    // own builds.
    for wrapper in [
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_RUSTC_WRAPPER",
    ] {
        env.push((wrapper.into(), None));
    }
    #[cfg(windows)]
    msvc(policy, env);
    Ok(())
}

/// Copies the worktree's `Cargo.lock` to `lockfile`, which Cargo uses in its place.
///
/// Cargo writes a workspace's lockfile when it resolves one without it, as for a library, which
/// it can't do in the worktree, so rust-analyzer would fall back to no dependencies, and no proc
/// macros. From Rust 1.97, Cargo takes `CARGO_RESOLVER_LOCKFILE_PATH` to keep it elsewhere. Each
/// start copies the worktree's again, so it follows a pull request that changes it.
fn seed_lockfile(worktree: &Path, lockfile: &Path) -> Result<()> {
    if let Some(folder) = lockfile.parent() {
        fs::create_dir_all(folder)
            .with_context(|| format!("Couldn't make {}", folder.display()))?;
    }
    match fs::read(worktree.join("Cargo.lock")) {
        Ok(locked) => fs::write(lockfile, locked)
            .with_context(|| format!("Couldn't write {}", lockfile.display()))?,
        // Cargo makes one, from the crates it has.
        Err(_) => {
            fs::remove_file(lockfile).ok();
        }
    }
    Ok(())
}

/// Tells Cargo and rustc where Visual Studio's linker and libraries are, which they can't find
/// from in a sandbox, since they ask a service for it that an AppContainer can't reach. Without
/// it, rustc falls back to whichever `link.exe` is first on the path, which may be another
/// program's.
#[cfg(windows)]
fn msvc(policy: &mut Policy, env: &mut Vec<(String, Option<OsString>)>) {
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
