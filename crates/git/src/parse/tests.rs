use std::path::Path;

use super::*;

#[test]
fn worktrees_marks_bare_and_missing_entries() {
    let output = b"worktree /repo.git\0bare\0\0\
            worktree /wt/a\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/a\0\0\
            worktree /wt/gone\0HEAD 2222222222222222222222222222222222222222\0detached\0prunable gitdir file points to non-existent location\0\0";
    let listed = worktrees(output);
    let checked_out: Vec<_> = listed.iter().map(|worktree| worktree.checked_out).collect();
    assert_eq!(checked_out, [false, true, false]);
    assert_eq!(listed[1].branch.as_deref(), Some("a"));
    assert_eq!(listed[2].branch, None);
}

#[test]
fn uncommitted_reads_every_kind_of_entry() {
    let output = b"1 MM N... 100644 100644 100644 aaaa bbbb src/a file.rs\0\
            2 R. N... 100644 100644 100644 aaaa bbbb R100 new.rs\0old.rs\0\
            u UU N... 100644 100644 100644 100644 aaaa bbbb cccc both.rs\0\
            ? notes.md\0";
    let files = uncommitted(output);
    let summary: Vec<_> = files
        .iter()
        .map(|file| (file.path.clone(), file.index, file.worktree))
        .collect();
    assert_eq!(
        summary,
        [
            (
                PathBuf::from("src/a file.rs"),
                Some(FileStatus::Modified),
                Some(FileStatus::Modified)
            ),
            (PathBuf::from("new.rs"), Some(FileStatus::Renamed), None),
            (PathBuf::from("both.rs"), None, Some(FileStatus::Conflicted)),
            (PathBuf::from("notes.md"), None, Some(FileStatus::Untracked)),
        ]
    );
    assert_eq!(files[1].renamed_from, Some(PathBuf::from("old.rs")));
}

#[test]
fn line_counts_reads_renames_and_binary_files() {
    let output = b"3\t1\tsrc/a.rs\0\
            0\t0\t\0old.rs\0new.rs\0\
            -\t-\timage.png\0";
    let counts = line_counts(output);
    assert_eq!(counts[Path::new("src/a.rs")], (3, 1));
    assert_eq!(counts[Path::new("new.rs")], (0, 0));
    assert_eq!(counts[Path::new("image.png")], (0, 0));
}
