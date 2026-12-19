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

/// Git doesn't call a locked worktree prunable, even once its folder is gone, so the backend
/// checks the folder itself.
#[test]
fn worktrees_reads_a_locked_entry() {
    let output = b"worktree /wt/locked\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/locked\0locked on a removable drive\0\0";
    let listed = worktrees(output);
    assert_eq!(listed[0].path, PathBuf::from("/wt/locked"));
    assert_eq!(listed[0].branch.as_deref(), Some("locked"));
    assert!(listed[0].checked_out);
}

#[test]
fn worktrees_strips_only_the_ref_prefix() {
    let output = b"worktree /wt\0HEAD 1111111111111111111111111111111111111111\0branch refs/heads/refs/heads/weird\0\0";
    assert_eq!(
        worktrees(output)[0].branch.as_deref(),
        Some("refs/heads/weird")
    );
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
fn uncommitted_lists_a_file_removed_from_the_index_once() {
    let output = b"1 D. N... 100644 000000 100644 aaaa 0000 f.rs\0? f.rs\0";
    let files = uncommitted(output);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].index, Some(FileStatus::Deleted));
    assert_eq!(files[0].worktree, Some(FileStatus::Untracked));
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

#[test]
fn log_reads_each_commit_with_its_files() {
    let output = b"\x1eaaaa\x1fbbbb cccc\x1fsecond\x1fbody line\n\0\n\
            :100644 100644 587be6b 587be6b R100\0g\0h\0\
            :100644 100644 1111111 2222222 M\0f\0\
            0\t0\t\0g\0h\0\
            2\t1\tf\0\
            \x1ebbbb\x1f\x1ffirst\x1f\0\n\
            :000000 100644 0000000 de98044 A\0f\0\
            3\t0\tf\0";
    let commits = log(output);
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].sha, "aaaa");
    assert_eq!(commits[0].description.as_deref(), Some("body line"));
    assert_eq!(commits[1].description, None);
    assert!(commits[0].merge, "two parents aren't a merge");
    assert!(!commits[1].merge, "a first commit is a merge");
    let second = &commits[0].files;
    assert_eq!(second[0].path, PathBuf::from("h"));
    assert_eq!(second[0].renamed_from, Some(PathBuf::from("g")));
    assert_eq!(second[0].index, Some(FileStatus::Renamed));
    assert_eq!((second[1].added, second[1].removed), (2, 1));
    assert_eq!(commits[1].files[0].index, Some(FileStatus::Added));
}
