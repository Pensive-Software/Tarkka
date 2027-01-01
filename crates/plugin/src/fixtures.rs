//! A tiny plugin, built for wasm32-wasip1-threads from `fixtures/test-plugin`, for tests to
//! install, and a plugin host for tests to run it in. See its `src/lib.rs` for what its language
//! server does.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

/// Installs the test plugin in `plugins`, the folder Tarkka finds plugins in, and returns its
/// folder.
pub fn install_test_plugin(plugins: &Path) -> PathBuf {
    let folder = plugins.join("test-plugin");
    fs::create_dir_all(&folder).expect("the plugin's folder can be made");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/test-plugin");
    fs::copy(source.join("plugin.toml"), folder.join("plugin.toml")).expect("a manifest");
    fs::copy(test_module(), folder.join("plugin.wasm")).expect("a module");
    folder
}

/// The test plugin's module, built the first time it's asked for. Building needs the
/// wasm32-wasip1-threads target, which `rust-toolchain.toml` installs.
pub fn test_module() -> PathBuf {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT.get_or_init(build).clone()
}

fn build() -> PathBuf {
    let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = crate_folder.join("fixtures/test-plugin/Cargo.toml");
    // Its own target folder, so building it never waits on the build that runs the tests.
    let target = crate_folder.join("../../target/plugin-fixtures");
    let cargo = option_env!("CARGO").unwrap_or("cargo");
    let status = Command::new(cargo)
        .args([
            "build",
            "--quiet",
            "--target",
            "wasm32-wasip1-threads",
            "--manifest-path",
        ])
        .arg(&manifest)
        .arg("--target-dir")
        .arg(&target)
        // The flags for Tarkka's own build, such as `-D warnings`, aren't for this one.
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .status()
        .expect("cargo runs");
    assert!(status.success(), "the test plugin didn't build");
    target.join("wasm32-wasip1-threads/debug/test_plugin.wasm")
}

/// Set in a test executable's environment to run it as a plugin host.
const HOST_ENV: &str = "TARKKA_TEST_PLUGIN_HOST";

/// How tests start a plugin host: this test executable, running only `test`, a test that calls
/// [`serve_if_host`].
pub fn host_command(test: &str) -> crate::HostCommand {
    crate::HostCommand {
        program: env::current_exe().expect("the test executable has a path"),
        args: [test, "--exact", "--nocapture", "--test-threads=1"]
            .map(Into::into)
            .into(),
        env: vec![(HOST_ENV.into(), "1".into())],
    }
}

/// Runs this test executable as a plugin host, when [`host_command`] started it, and does nothing
/// otherwise.
pub fn serve_if_host() {
    if env::var_os(HOST_ENV).is_some() {
        std::process::exit(crate::run_host());
    }
}

#[cfg(test)]
#[test]
fn plugin_host() {
    serve_if_host();
}

/// A host that never says it's one, when [`host_command`] started it.
#[cfg(test)]
#[test]
fn silent_host() {
    if env::var_os(HOST_ENV).is_some() {
        std::thread::sleep(std::time::Duration::from_secs(120));
    }
}
