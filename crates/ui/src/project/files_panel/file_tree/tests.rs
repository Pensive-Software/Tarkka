use super::*;
use crate::project::tree::RowKind;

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
    let rows = rows(&files, &HashSet::new(), "PALETTE", &options());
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
    let rows = rows(&files, &folders(&files), "", &options());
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
fn dotfiles_and_ignored_entries_follow_their_settings() {
    let files = WorktreeFiles {
        files: vec![".gitignore".into(), "src/lib.rs".into()],
        ignored_files: vec!["notes.log".into()],
        ignored_folders: vec!["target".into()],
    };
    let rows = rows(&files, &HashSet::new(), "", &options());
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
    assert_eq!(
        target.kind,
        RowKind::Folder {
            open: false,
            openable: false
        }
    );

    let hidden = TreeOptions {
        dotfiles: false,
        ignored: IgnoredFiles::Hidden,
        ..options()
    };
    assert_eq!(
        names(&super::rows(&files, &HashSet::new(), "", &hidden)),
        [(0, "src")]
    );
}
