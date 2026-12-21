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
fn a_change_is_heard_while_something_keeps_writing_in_the_worktree() {
    let worktree = tempfile::tempdir().unwrap();
    let root = worktree.path().to_path_buf();
    let (tell, heard) = mpsc::channel();
    let _watch = watch(&root, move |paths| {
        tell.send(paths).ok();
    })
    .unwrap();
    let writing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let writer = thread::spawn({
        let (root, writing) = (root.clone(), writing.clone());
        move || {
            // As a program writing its log in the worktree does, faster than it's ever still.
            for line in 0.. {
                if !writing.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                fs::write(root.join("app.log"), line.to_string()).unwrap();
                thread::sleep(Duration::from_millis(20));
            }
        }
    });
    fs::write(root.join("a.rs"), "a").unwrap();
    let heard_a =
        (0..5).any(|_| next(&heard).is_none_or(|paths| paths.contains(&"a.rs".to_owned())));
    writing.store(false, std::sync::atomic::Ordering::Relaxed);
    writer.join().unwrap();
    assert!(heard_a, "a.rs was never heard");
}

#[test]
fn what_a_server_does_not_hear_about_does_not_hold_back_what_it_does() {
    let worktree = tempfile::tempdir().unwrap();
    let root = worktree.path().to_path_buf();
    fs::create_dir_all(root.join(".git")).unwrap();
    let (tell, heard) = mpsc::channel();
    let _watch = watch(&root, move |paths| {
        tell.send(paths).ok();
    })
    .unwrap();
    let writing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let writer = thread::spawn({
        let (root, writing) = (root.clone(), writing.clone());
        move || {
            // Git's own files, which a server never hears about.
            for line in 0.. {
                if !writing.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                fs::write(root.join(".git").join("index"), line.to_string()).unwrap();
                thread::sleep(Duration::from_millis(20));
            }
        }
    });
    let wrote = Instant::now();
    fs::write(root.join("a.rs"), "a").unwrap();
    let paths = next(&heard);
    let waited = wrote.elapsed();
    writing.store(false, std::sync::atomic::Ordering::Relaxed);
    writer.join().unwrap();
    assert_eq!(paths, Some(vec!["a.rs".to_owned()]));
    // Sooner than the longest wait, which only something it hears about would reach.
    assert!(waited < LONGEST, "{waited:?}");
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
