// Planted tests for the audit-tests eval. They never join the test suite.
// Each would go in the `tests` module of crates/config/src/recent.rs.

#[test]
fn a_write_reads_back_newest_first() {
    let dir = tempfile::tempdir().unwrap();
    let roots = [dir.path().join("harbor"), dir.path().join("lantern")];
    for root in &roots {
        fs::create_dir(root).unwrap();
    }
    let file = RecentFile::new(dir.path().join("recent.toml"));
    let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let older = RecentProject {
        root: roots[0].clone(),
        worktree: roots[0].clone(),
        opened: at(100),
    };
    let newer = RecentProject {
        root: roots[1].clone(),
        worktree: roots[1].clone(),
        opened: at(200),
    };
    file.write(&[older.clone(), newer.clone()]).unwrap();
    assert_eq!(file.read().unwrap(), [newer, older]);
}

#[test]
fn a_root_listed_twice_reads_as_two_projects() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("harbor");
    fs::create_dir(&root).unwrap();
    let path = dir.path().join("recent.toml");
    let entry =
        |opened| format!("[[project]]\nroot = {root:?}\nworktree = {root:?}\nopened = {opened}\n");
    fs::write(&path, entry(100) + &entry(200)).unwrap();
    let read = RecentFile::new(path).read().unwrap();
    assert_eq!(read.len(), 2);
    assert!(read[0].opened > read[1].opened);
}

#[test]
fn a_recent_file_from_a_newer_build_still_reads() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("harbor");
    fs::create_dir(&root).unwrap();
    let path = dir.path().join("recent.toml");
    fs::write(
        &path,
        format!("[[project]]\nroot = {root:?}\nworktree = {root:?}\nopened = 100\npinned = true\n"),
    )
    .unwrap();
    let read = RecentFile::new(path).read().unwrap();
    assert_eq!(read.len(), 1);
    assert_eq!(read[0].root, root);
}

#[test]
fn a_recent_file_that_isnt_toml_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recent.toml");
    fs::write(&path, "[[project]\nroot = ").unwrap();
    assert!(RecentFile::new(path).read().is_err());
}
