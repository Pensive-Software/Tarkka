use std::time::{Duration, Instant};

use super::*;

fn crate_in(registry: &Path, folder: &str, manifest: &str) {
    let folder = registry.join(folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("Cargo.toml"), manifest).unwrap();
}

#[test]
fn a_download_fills_as_the_crates_left_go_down() {
    let mut progress = CargoProgress::new(PathBuf::new(), PathBuf::new());
    progress.began(DOWNLOAD);
    let mut says = |message| progress.reported(DOWNLOAD, message);
    assert_eq!(says("cargo metadata:     Updating crates.io index"), None);
    // As Cargo finds what to download, it draws over what it said.
    let found = "cargo metadata:  Downloading 0 crates   \r Downloading 1 crate    \r \
                 Downloading 8 crates, remaining bytes: 211.2KiB   \r  Downloaded syn v2.0.1";
    assert_eq!(says(found), Some(0.));
    assert_eq!(
        says(" Downloading 6 crates, extracting libc ..."),
        Some(0.25)
    );
    // Lines that don't say, and another Cargo with more left, take nothing back.
    assert_eq!(says("cargo metadata:  Downloading crates ..."), Some(0.25));
    assert_eq!(says(" Downloading 7 crates"), Some(0.25));
    assert_eq!(says(" Downloading 1 crate"), Some(0.875));
    // One with more than there ever were starts again.
    assert_eq!(says(" Downloading 10 crates"), Some(0.));
    assert_eq!(says(" Downloading 5 crates"), Some(0.5));

    progress.began(DOWNLOAD);
    assert_eq!(
        progress.reported(DOWNLOAD, "querying project metadata"),
        None
    );
    assert_eq!(
        progress.reported("Roots Scanned", "Downloading 2 crates"),
        None
    );
}

#[test]
fn a_build_fills_by_the_scripts_and_macros_of_the_crates_downloaded() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().join("cargo-home");
    let registry = home.join("registry/src/index.crates.io-1");
    crate_in(&registry, "a-1.0.0", "[package]\nbuild = \"build.rs\"");
    crate_in(
        &registry,
        "b-1.0.0",
        "[package]\nbuild = false\n[lib]\nproc-macro = true",
    );
    crate_in(&registry, "c-1.0.0", "[package]\nbuild = false");
    crate_in(&registry, "d-1.0.0", "[package]");
    fs::write(registry.join("d-1.0.0/build.rs"), "").unwrap();
    // Not the version that's locked, and not in the registry, though a name leads to it.
    crate_in(&registry, "a-2.0.0", "[package]\nbuild = \"build.rs\"");
    crate_in(
        folder.path(),
        "out-1.0.0",
        "[package]\nbuild = \"build.rs\"",
    );
    let out = "../../../../out";
    assert!(registry.join(format!("{out}-1.0.0")).exists());
    let locked: String = ["a", "b", "c", "d", "elsewhere", out]
        .map(|name| format!("[[package]]\nname = \"{name}\"\nversion = \"1.0.0\"\n"))
        .concat();
    let lockfile = folder.path().join("Cargo.lock");
    fs::write(&lockfile, locked).unwrap();
    assert_eq!(count(&lockfile, &home), 3);
    assert_eq!(count(&folder.path().join("none.lock"), &home), 0);

    let mut progress = CargoProgress::new(lockfile, home);
    progress.began(BUILD);
    let waited = Instant::now();
    while progress.to_build.get().is_none() {
        assert!(waited.elapsed() < Duration::from_secs(30), "never counted");
        thread::sleep(Duration::from_millis(1));
    }
    let mut says = |message| progress.reported(BUILD, message);
    assert_eq!(says("build script a run"), Some(1. / 3.));
    assert_eq!(says("build script a run"), Some(1. / 3.));
    assert_eq!(says("proc-macro b built"), Some(2. / 3.));
    assert_eq!(says("build script d run"), Some(1.));
    // The workspace's own aren't counted.
    assert_eq!(says("build script app run"), Some(1.));
}
