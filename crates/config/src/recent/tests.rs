use super::*;

model::recent_contract!(keeps_the_recent_contract, |check| {
    let dir = tempfile::tempdir().unwrap();
    let roots = [dir.path().join("harbor"), dir.path().join("lantern")];
    for root in &roots {
        fs::create_dir(root).unwrap();
    }
    let not_created_yet = dir.path().join("state/tarkka");
    check(&RecentFiles::new(not_created_yet), [&roots[0], &roots[1]]);
});

#[test]
fn a_project_whose_root_is_gone_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let files = RecentFiles::new(dir.path().into());
    let gone = RecentProject {
        root: dir.path().join("gone"),
        worktree: dir.path().join("gone"),
        opened: SystemTime::UNIX_EPOCH,
    };
    files.write(&[gone]).unwrap();
    assert_eq!(files.read().unwrap(), []);
}

#[test]
fn the_tabs_of_a_worktree_that_is_gone_are_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let files = RecentFiles::new(dir.path().into());
    let tabs = |worktree| WorktreeTabs {
        worktree,
        tabs: model::OpenTabs::default(),
    };
    let here = tabs(dir.path().into());
    let gone = tabs(dir.path().join("gone"));
    files.write_tabs(&[gone, here.clone()]).unwrap();
    assert_eq!(files.read_tabs().unwrap(), [here]);
}
