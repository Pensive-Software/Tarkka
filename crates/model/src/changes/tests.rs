use super::*;
use crate::fixtures;

#[test]
fn a_merge_names_its_sides_by_branch_and_a_rebase_calls_theirs_your_commit() {
    let merging = InProgress::Merge(Merging {
        from: "master".into(),
        message: "Merge branch 'master'".into(),
        conflicted: Vec::new(),
    });
    let branch = SharedString::from("morgan/ui-scaling");
    assert_eq!(
        merging.sides(Some(&branch)),
        ["morgan/ui-scaling", "master"]
    );
    assert_eq!(merging.sides(None), ["HEAD", "master"]);
    let rebasing = InProgress::Rebase(fixtures::rebasing());
    assert_eq!(
        rebasing.sides(Some(&branch)),
        ["origin/morgan/ui-scaling", "your commit"]
    );
}

#[test]
fn staging_a_conflicted_file_resolves_it() {
    let mut file = fixtures::changes().uncommitted[3].clone();
    file.worktree = Some(FileStatus::Conflicted);
    file.set_staged(true);
    assert_eq!(file.index, Some(FileStatus::Modified));
    file.worktree = Some(FileStatus::Conflicted);
    file.set_staged(false);
    assert_eq!(file.worktree, Some(FileStatus::Modified));
}

#[test]
fn staging_everything_then_one_file_less() {
    let mut changes = fixtures::changes();
    changes.set_all_staged(true);
    assert_eq!(changes.staging(), Staging::Staged);
    let first = changes.uncommitted[0].path.clone();
    changes.set_staged(&first, false);
    assert_eq!(changes.staging(), Staging::Partly);
    assert_eq!(changes.staged_count(), changes.uncommitted.len() - 1);
}

#[test]
fn unstaging_a_new_file_makes_it_untracked_again() {
    let mut file = fixtures::changes().uncommitted[1].clone();
    assert_eq!(file.index, Some(FileStatus::Added));
    file.set_staged(false);
    assert_eq!(file.worktree, Some(FileStatus::Untracked));
    file.set_staged(true);
    assert_eq!(file.index, Some(FileStatus::Added));
}

#[test]
fn unstaging_a_rename_also_unstages_the_path_it_came_from() {
    let mut changes = fixtures::changes();
    let renamed = &mut changes.uncommitted[0];
    renamed.renamed_from = Some("crates/old.rs".into());
    let paths = [renamed.path.clone()];
    assert_eq!(changes.staging_pathspecs(&paths, true), paths);
    let from = PathBuf::from("crates/old.rs");
    assert_eq!(
        changes.staging_pathspecs(&paths, false),
        [from, paths[0].clone()]
    );
}

#[test]
fn the_files_in_a_folder_are_listed_together() {
    let mut changes = fixtures::changes();
    // As Git lists them, with a new file after the rest.
    let files = [
        "docs/a.md",
        "src/UI/d.rs",
        "src/b.rs",
        "src/ui/c.rs",
        "src/ui/e.rs",
        "src/z.rs",
        "src/new.rs",
    ];
    changes.uncommitted = files.map(|it| FileChange::at(it.into())).into();
    changes.sort_files();
    let paths = changes.uncommitted.iter().map(|file| file.path.as_path());
    let folders: Vec<_> = paths.filter_map(Path::parent).collect();
    let folders: Vec<_> = folders.chunk_by(PartialEq::eq).map(|it| it[0]).collect();
    assert_eq!(folders, ["docs", "src", "src/UI", "src/ui"].map(Path::new));
}
