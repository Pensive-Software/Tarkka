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

#[cfg(unix)]
#[test]
fn a_worktree_whose_path_isnt_unicode_doesnt_stop_the_others_tabs_being_kept() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    let dir = tempfile::tempdir().unwrap();
    let files = RecentFiles::new(dir.path().into());
    let tabs = |worktree: &OsStr| WorktreeTabs {
        worktree: worktree.into(),
        tabs: model::OpenTabs::default(),
    };
    let harbor = tabs("harbor".as_ref());
    let unwritable = tabs(OsStr::from_bytes(b"caf\xe9"));
    files.write_tabs(&[unwritable, harbor.clone()]).unwrap();
    assert_eq!(files.read_tabs().unwrap(), [harbor]);
}
