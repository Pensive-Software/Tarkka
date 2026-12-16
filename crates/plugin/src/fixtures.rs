//! A tiny plugin, built for wasm32-wasip1-threads from `fixtures/test-plugin`, for tests to install. See
//! its `src/lib.rs` for what its language server does.

use std::{
    fs,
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
