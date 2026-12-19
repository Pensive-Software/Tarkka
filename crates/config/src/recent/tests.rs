use super::*;

model::recent_contract!(keeps_the_recent_contract, |check| {
    let dir = tempfile::tempdir().unwrap();
    let roots = [dir.path().join("harbor"), dir.path().join("lantern")];
    for root in &roots {
        fs::create_dir(root).unwrap();
    }
    let not_created_yet = dir.path().join("state/tarkka/recent.toml");
    check(&RecentFile::new(not_created_yet), [&roots[0], &roots[1]]);
});

#[test]
fn a_project_whose_root_is_gone_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let file = RecentFile::new(dir.path().join("recent.toml"));
    let gone = RecentProject {
        root: dir.path().join("gone"),
        worktree: dir.path().join("gone"),
        opened: SystemTime::UNIX_EPOCH,
    };
    file.write(&[gone]).unwrap();
    assert_eq!(file.read().unwrap(), []);
}
