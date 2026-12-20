use super::*;

#[test]
fn a_folder_is_added_only_when_every_change_inside_is_new() {
    let statuses = HashMap::from([
        (PathBuf::from("src/new/a.rs"), FileStatus::Untracked),
        (PathBuf::from("src/new/b.rs"), FileStatus::Added),
        (PathBuf::from("src/lib.rs"), FileStatus::Modified),
        (PathBuf::from("docs/gone.md"), FileStatus::Deleted),
        (PathBuf::from("README.md"), FileStatus::Modified),
    ]);
    let folders = folder_statuses(&statuses);
    let status = |folder: &str| folders.get(Path::new(folder)).copied();
    assert_eq!(status("src/new"), Some(FileStatus::Added));
    assert_eq!(status("src"), Some(FileStatus::Modified));
    assert_eq!(status("docs"), Some(FileStatus::Modified));
    assert_eq!(folders.len(), 3, "only folders with changes inside");
}
