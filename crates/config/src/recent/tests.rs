use model::{OpenTab, OpenTabs, TabRow};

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
        tabs: OpenTabs::default(),
    };
    let harbor = tabs("harbor".as_ref());
    let unwritable = tabs(OsStr::from_bytes(b"caf\xe9"));
    files.write_tabs(&[unwritable, harbor.clone()]).unwrap();
    assert_eq!(files.read_tabs().unwrap(), [harbor]);
}

/// Tarkka 0.1.5 had only files as tabs, and didn't say which page showed.
#[test]
fn tabs_from_before_an_update_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let before = r#"
        [[worktree]]
        worktree = "harbor"

        [worktree.tabs]
        unpicked = "left_on_page"

        [worktree.tabs.first]
        files = ["README.md", "src/main.rs"]
        selected = 1
        pages = [0]
    "#;
    fs::write(dir.path().join("tabs.toml"), before).unwrap();
    let read = RecentFiles::new(dir.path().into()).read_tabs().unwrap();
    let tabs = ["README.md", "src/main.rs"].map(|file| OpenTab::File(file.into()));
    let first = TabRow {
        tabs: tabs.into(),
        selected: Some(1),
        preview: None,
        pages: vec![0],
        side_by_side: Vec::new(),
    };
    let tabs = OpenTabs {
        first,
        ..OpenTabs::default()
    };
    let worktree = "harbor".into();
    assert_eq!(read, [WorktreeTabs { worktree, tabs }]);
}

#[test]
fn a_worktree_whose_tabs_cant_be_read_doesnt_lose_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let files = RecentFiles::new(dir.path().into());
    let harbor = WorktreeTabs {
        worktree: "harbor".into(),
        tabs: OpenTabs::default(),
    };
    files.write_tabs(std::slice::from_ref(&harbor)).unwrap();
    let path = dir.path().join("tabs.toml");
    let newer = r#"
        [[worktree]]
        worktree = "tarkka"

        [worktree.tabs.first]
        files = [{ terminal = "zsh" }]
        pages = []
    "#;
    let text = fs::read_to_string(&path).unwrap() + newer;
    fs::write(&path, text).unwrap();
    assert_eq!(files.read_tabs().unwrap(), [harbor]);
}
