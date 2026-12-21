use super::*;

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
    let found = discover(root.path());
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
    let found = discover(root.path());
    assert_eq!(found.plugins.len(), 1);
    assert_eq!(found.problems.len(), 2, "{:?}", found.problems);
}

#[test]
fn no_folder_is_no_plugins() {
    let root = tempfile::tempdir().unwrap();
    let found = discover(&root.path().join("missing"));
    assert!(found.plugins.is_empty() && found.problems.is_empty());
}
