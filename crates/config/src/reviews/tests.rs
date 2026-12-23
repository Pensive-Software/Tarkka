use super::*;

model::reviews_contract!(keeps_the_reviews_contract, |check| {
    let dir = tempfile::tempdir().unwrap();
    check(&ReviewsFolder::new(dir.path().join("state/tarkka/reviews")));
});

/// As one a newer Tarkka wrote would be.
#[test]
fn a_file_that_can_t_be_read_fails_and_stays() {
    let dir = tempfile::tempdir().unwrap();
    let folder = ReviewsFolder::new(dir.path().to_path_buf());
    let (worktree, source) = (Path::new("/code/harbor"), Source::Uncommitted);
    let path = folder.file(worktree, &source);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "written = \"later\"\n").unwrap();
    assert!(folder.read(worktree, &source).is_err());
    folder
        .forget_read(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
        .unwrap();
    assert!(path.exists());
}

#[test]
fn forgetting_goes_on_past_a_file_that_isn_t_a_worktree_s_folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = ReviewsFolder::new(dir.path().to_path_buf());
    let (worktree, source) = (Path::new("/code/harbor"), Source::Uncommitted);
    let path = folder.file(worktree, &source);
    let read = SavedFile {
        path: "a.rs".into(),
        id: "a".into(),
        changed: 3,
        read: vec![0..1, 2..3],
        texts: None,
    };
    let review = SavedReview {
        files: vec![read],
        ..SavedReview::default()
    };
    let at = |seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    folder.write(worktree, &source, &review, at(1)).unwrap();
    fs::write(dir.path().join(".DS_Store"), "").unwrap();
    folder.forget_read(at(2)).unwrap();
    assert!(!path.exists());
}
