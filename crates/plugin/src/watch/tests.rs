use std::{fs, sync::mpsc};

use super::*;

/// Waits for what the watcher says next, which comes once the worktree's been still a moment.
fn next(heard: &mpsc::Receiver<Option<Vec<String>>>) -> Option<Vec<String>> {
    heard
        .recv_timeout(Duration::from_secs(10))
        .expect("the watcher said nothing")
}

#[test]
fn a_change_is_heard_once_the_worktree_is_still_without_gits_own_files() {
    let worktree = tempfile::tempdir().unwrap();
    let root = worktree.path();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    let (tell, heard) = mpsc::channel();
    let _watch = watch(root, move |paths| {
        tell.send(paths).ok();
    })
    .unwrap();
    fs::write(root.join("src").join("a.rs"), "a").unwrap();
    fs::write(root.join("b.rs"), "b").unwrap();
    fs::write(root.join(".git").join("index"), "git's own").unwrap();
    let paths = next(&heard).unwrap();
    assert!(
        paths.contains(&"src/a.rs".to_owned()) && paths.contains(&"b.rs".to_owned()),
        "{paths:?}"
    );
    assert!(
        !paths.iter().any(|path| path.starts_with(".git")),
        "{paths:?}"
    );

    fs::remove_file(root.join("b.rs")).unwrap();
    assert_eq!(next(&heard), Some(vec!["b.rs".to_owned()]));
}

#[test]
fn a_path_out_of_the_worktree_or_in_git_is_left_out() {
    let root = Path::new("/work");
    assert_eq!(
        relative(root, &root.join("src/a.rs")),
        Some("src/a.rs".into())
    );
    assert_eq!(relative(root, &root.join(".git/HEAD")), None);
    assert_eq!(relative(root, root), None);
    assert_eq!(relative(root, Path::new("/elsewhere/a.rs")), None);
}
