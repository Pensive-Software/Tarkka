use std::sync::Arc;

use model::FolderContents;

use super::*;
use crate::tree::RowKind;

fn files(paths: &[&str]) -> WorktreeFiles {
    WorktreeFiles {
        files: paths.iter().map(PathBuf::from).collect(),
        ..WorktreeFiles::default()
    }
}

fn options() -> TreeOptions {
    TreeOptions {
        dotfiles: true,
        ignored: IgnoredFiles::Dimmed,
        fold: true,
        sort: Sort::FoldersFirst,
    }
}

fn names(rows: &[Row]) -> Vec<(usize, &str)> {
    rows.iter()
        .map(|row| (row.depth, row.name.as_str()))
        .collect()
}

#[test]
fn a_filter_keeps_matches_and_opens_the_folders_above_them() {
    let files = files(&["src/palette.rs", "src/root.rs", "docs/palette.md"]);
    let rows = rows(
        &files,
        &OpenedFolders::new(),
        &HashSet::new(),
        "PALETTE",
        &options(),
    );
    assert_eq!(
        names(&rows),
        [
            (0, "docs"),
            (1, "palette.md"),
            (0, "src"),
            (1, "palette.rs")
        ]
    );
}

#[test]
fn opening_every_folder_shows_every_file() {
    let files = WorktreeFiles {
        files: vec!["src/project/tree.rs".into(), "README.md".into()],
        ignored_files: vec!["logs/today/run.log".into()],
        ignored_folders: vec!["target".into()],
    };
    let rows = rows(
        &files,
        &OpenedFolders::new(),
        &folders(&files),
        "",
        &options(),
    );
    assert_eq!(
        names(&rows),
        [
            (0, "logs/today"),
            (1, "run.log"),
            (0, "src/project"),
            (1, "tree.rs"),
            (0, "target"),
            (0, "README.md")
        ]
    );
}

#[test]
fn an_ignored_folder_shows_what_was_read_while_its_open() {
    let files = WorktreeFiles {
        files: vec!["README.md".into()],
        ignored_folders: vec!["target".into()],
        ..WorktreeFiles::default()
    };
    let contents = |files: &[&str], folders: &[&str]| {
        let paths = |paths: &[&str]| paths.iter().map(PathBuf::from).collect();
        let (files, folders) = (paths(files), paths(folders));
        Arc::new(FolderContents { files, folders })
    };
    let opened = OpenedFolders::from([
        ("target".into(), contents(&[], &["target/debug"])),
        ("target/debug".into(), contents(&["target/debug/app"], &[])),
    ]);
    let shown = |open: &[&str], filter| {
        let open = open.iter().map(PathBuf::from).collect();
        rows(&files, &opened, &open, filter, &options())
    };
    let both = shown(&["target", "target/debug"], "");
    assert_eq!(
        names(&both),
        [(0, "target"), (1, "debug"), (2, "app"), (0, "README.md")]
    );
    assert!(both[..3].iter().all(|row| row.ignored));
    assert_eq!(
        names(&shown(&["target/debug"], "")),
        [(0, "target"), (0, "README.md")]
    );
    assert!(shown(&["target", "target/debug"], "app").is_empty());
}

#[test]
fn dotfiles_and_ignored_entries_follow_their_settings() {
    let files = WorktreeFiles {
        files: vec![".gitignore".into(), "src/lib.rs".into()],
        ignored_files: vec!["notes.log".into()],
        ignored_folders: vec!["target".into()],
    };
    let rows = rows(
        &files,
        &OpenedFolders::new(),
        &HashSet::new(),
        "",
        &options(),
    );
    assert_eq!(
        names(&rows),
        [
            (0, "src"),
            (0, "target"),
            (0, ".gitignore"),
            (0, "notes.log")
        ]
    );
    let target = &rows[1];
    assert!(target.ignored);
    assert_eq!(target.kind, RowKind::Folder { open: false });

    let hidden = TreeOptions {
        dotfiles: false,
        ignored: IgnoredFiles::Hidden,
        ..options()
    };
    assert_eq!(
        names(&super::rows(
            &files,
            &OpenedFolders::new(),
            &HashSet::new(),
            "",
            &hidden
        )),
        [(0, "src")]
    );
}
