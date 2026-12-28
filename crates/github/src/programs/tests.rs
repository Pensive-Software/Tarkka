use super::*;

#[test]
fn relative_folders_on_the_path_are_never_searched() {
    let folder = env::temp_dir();
    let path = [PathBuf::new(), ".".into(), "bin".into(), folder.clone()];
    assert_eq!(on_path(&env::join_paths(path).unwrap()), [folder]);
}
