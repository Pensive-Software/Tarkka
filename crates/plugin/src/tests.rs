use std::{
    thread,
    time::{Duration, Instant},
};

use super::*;

/// Waits for `check`, which needs a lock that was just let go. A program that another test is
/// starting has the open lock file too until it runs, which keeps it locked.
#[track_caller]
pub(crate) fn once_let_go(mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < deadline, "it never came true");
        thread::sleep(Duration::from_millis(10));
    }
}

fn install(root: &Path, folder: &str, id: &str) {
    let folder = root.join(folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join(MANIFEST),
        format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\n"),
    )
    .unwrap();
}

#[test]
fn plugins_are_found_by_their_manifests() {
    let root = tempfile::tempdir().unwrap();
    install(root.path(), "b", "beta");
    install(root.path(), "a", "alpha");
    fs::create_dir(root.path().join("not-a-plugin")).unwrap();
    install(root.path(), ".being-installed", "gamma");
    let found = discover(root.path(), None);
    let ids: Vec<_> = found
        .plugins
        .iter()
        .map(|p| p.manifest.id.as_str())
        .collect();
    assert_eq!(ids, ["alpha", "beta"]);
    assert!(found.problems.is_empty(), "{:?}", found.problems);
}

#[test]
fn a_broken_or_repeated_plugin_is_left_out_with_why() {
    let root = tempfile::tempdir().unwrap();
    install(root.path(), "a", "alpha");
    install(root.path(), "b", "alpha");
    fs::create_dir(root.path().join("c")).unwrap();
    fs::write(root.path().join("c").join(MANIFEST), "id = 3").unwrap();
    let found = discover(root.path(), None);
    assert_eq!(found.plugins.len(), 1);
    assert_eq!(found.problems.len(), 2, "{:?}", found.problems);
}

#[test]
fn no_folder_is_no_plugins() {
    let root = tempfile::tempdir().unwrap();
    let found = discover(&root.path().join("missing"), None);
    assert!(found.plugins.is_empty() && found.problems.is_empty());
}

#[test]
fn a_zip_is_unpacked_into_the_cache_and_removed_with_its_plugin() {
    use std::io::Write as _;

    let (root, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let path = root.path().join("alpha.zip");
    let write = |version: &str| {
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(MANIFEST, options).unwrap();
        write!(
            zip,
            "id = \"alpha\"\nname = \"a\"\nversion = \"{version}\"\n"
        )
        .unwrap();
        zip.start_file("data/words.txt", options).unwrap();
        zip.write_all(b"words").unwrap();
        zip.finish().unwrap();
    };
    let find = || {
        let found = discover(root.path(), Some(cache.path()));
        assert!(found.problems.is_empty(), "{:?}", found.problems);
        found.plugins.into_iter().next()
    };
    write("1");
    let first = find().unwrap();
    assert!(first.folder.starts_with(cache.path()));
    assert!(first.folder.join("data/words.txt").is_file());
    assert!(!first.bundled);
    assert_eq!(find().unwrap().revision, first.revision);

    write("2");
    let second = find().unwrap();
    assert_ne!(second.revision, first.revision);
    // A server may still be running from it.
    assert!(first.folder.is_dir());
    let old = first.folder.clone();
    drop(first);
    fs::remove_file(&path).unwrap();
    once_let_go(|| {
        assert!(find().is_none());
        !old.exists()
    });
}

#[test]
fn a_broken_zip_is_left_out_with_why() {
    let (root, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    fs::write(root.path().join("half.zip"), "PK").unwrap();
    install(root.path(), "a", "alpha");
    let found = discover(root.path(), Some(cache.path()));
    assert_eq!((found.plugins.len(), found.problems.len()), (1, 1));
}

#[test]
fn a_folder_being_written_has_a_new_revision_once_a_file_changes() {
    let root = tempfile::tempdir().unwrap();
    install(root.path(), "a", "alpha");
    let revision = || discover(root.path(), None).plugins[0].revision.clone();
    let before = revision();
    assert_eq!(revision(), before);
    fs::write(root.path().join("a/module.wasm"), "new").unwrap();
    assert_ne!(revision(), before);
}

#[test]
fn a_plugin_is_trusted_with_every_file_it_has() {
    let root = tempfile::tempdir().unwrap();
    install(root.path(), "a", "alpha");
    let folder = root.path().join("a");
    fs::create_dir(folder.join("data")).unwrap();
    fs::write(folder.join("module.wasm"), "module").unwrap();
    fs::write(folder.join("data/init.gradle"), "script").unwrap();
    let fingerprint = || Plugin::load(&folder).unwrap().fingerprint;
    let before = fingerprint();
    for file in ["module.wasm", "data/init.gradle"] {
        let was = fs::read(folder.join(file)).unwrap();
        // As long as it was.
        fs::write(folder.join(file), was.to_ascii_uppercase()).unwrap();
        assert_ne!(fingerprint(), before, "{file}");
        fs::write(folder.join(file), was).unwrap();
        assert_eq!(fingerprint(), before, "{file}");
    }
    fs::rename(folder.join("module.wasm"), folder.join("other.wasm")).unwrap();
    assert_ne!(fingerprint(), before);
}
