//! Checks the commits the changes list: the branch's own, and the base's before them.

use std::path::Path;

use crate::{Blamed, Changes, Commit, Earlier, FileChange, FileStatus, GitBackend, Source, Trust};
use Trust::Trusted;

use super::support::{as_ruled, changes, checked_versions, files_in, find};

pub(super) fn commit_versions_match_the_changes(backend: &dyn GitBackend, worktree: &Path) {
    let commits = changes(backend, worktree).commits;
    let files = commits.iter().map(|commit| {
        let files = files_in(backend, worktree, &commit.sha);
        let source = Source::Commit(commit.sha.clone());
        checked_versions(backend, worktree, source, &files);
        files.to_vec()
    });
    let files = files.collect::<Vec<_>>().concat();
    find(
        files.iter(),
        &[FileStatus::Renamed],
        "a commit that renames a file",
    );
    find(
        files.iter(),
        &[FileStatus::Deleted],
        "a commit that deletes a file",
    );
}

/// Asking for fewer of the base's commits gives the newest of them, none of them the branch's own.
pub(super) fn earlier_commits_stop_at_the_count(backend: &dyn GitBackend, worktree: &Path) {
    let shas = |count| -> Vec<_> {
        let changes = backend
            .changes(worktree, Trusted, Earlier::up_to(count), None)
            .unwrap();
        for commit in &changes.earlier {
            let own = changes.commits.iter().any(|own| own.sha == commit.sha);
            assert!(!own, "{} is the branch's own", commit.sha);
        }
        changes
            .earlier
            .into_iter()
            .map(|commit| commit.sha)
            .collect()
    };
    let all = shas(usize::MAX);
    assert_eq!(shas(2), all[..all.len().min(2)]);
    assert!(shas(0).is_empty());
}

pub(super) fn earlier_commits_leave_out_merges_when_asked(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let listed = |merges| -> Vec<_> {
        let earlier = Earlier {
            count: usize::MAX,
            merges,
        };
        let changes = backend.changes(worktree, Trusted, earlier, None).unwrap();
        let commits = changes.earlier.into_iter();
        commits.map(|commit| (commit.sha, commit.merge)).collect()
    };
    let mut kept = listed(true);
    kept.retain(|(_, merge)| !merge);
    assert_eq!(listed(false), kept);
}

pub(super) fn a_base_the_repository_lacks_is_reported_and_guessed(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let guessed = changes(backend, worktree);
    assert_eq!(guessed.unknown_base, None);
    let named = backend
        .changes(worktree, Trusted, Earlier::up_to(0), Some("no-such-branch"))
        .unwrap();
    assert_eq!(named.unknown_base.as_deref(), Some("no-such-branch"));
    let branch = |changes: &Changes| changes.base.as_ref().map(|base| base.branch.clone());
    assert_eq!(branch(&named), branch(&guessed));
    let shas = |changes: &Changes| -> Vec<_> {
        changes
            .commits
            .iter()
            .map(|commit| commit.sha.clone())
            .collect()
    };
    assert_eq!(shas(&named), shas(&guessed));
}

/// An amend leaves the commit it replaced on no branch, so the changes no longer list it.
pub(super) fn a_commit_is_read_by_itself_listed_or_not(backend: &dyn GitBackend, worktree: &Path) {
    let summaries = |files: &[FileChange]| -> Vec<_> {
        let file = |it: &FileChange| {
            let from = it.renamed_from.clone();
            (it.path.clone(), from, it.index, it.added, it.removed)
        };
        files.iter().map(file).collect()
    };
    let read = |commit: &Commit| {
        let read = backend.commit_changes(worktree, Trusted, &commit.sha);
        let read = read.unwrap();
        assert_eq!(read.title, commit.title);
        assert_eq!(read.description, commit.description);
        let source = Source::Commit(commit.sha.clone());
        let versions = checked_versions(backend, worktree, source, &read.files);
        let parents = versions.into_iter().map(|it| it.old_source.origin);
        (summaries(&read.files), parents.collect::<Vec<_>>())
    };
    let earlier = Earlier::up_to(usize::MAX);
    let listed = backend.changes(worktree, Trusted, earlier, None).unwrap();
    let commits = listed.commits.iter().chain(&listed.earlier);
    let before: Vec<_> = commits.map(read).collect();
    for missing in ["0123456789".repeat(4).as_str(), "--all"] {
        let read = backend.commit_changes(worktree, Trusted, missing);
        assert!(read.is_err(), "it read a commit for {missing}");
    }

    let amended = backend.amend(worktree, Trusted, "Amended by the contract");
    if !as_ruled(amended, listed.can_rewrite(), "amending") {
        return;
    }
    let replaced = &listed.commits[0];
    let now = changes(backend, worktree);
    assert!(now.commit(&replaced.sha).is_none(), "it's still listed");

    let path = Path::new("committed-after-the-amend.txt");
    backend.create_file(worktree, path).unwrap();
    backend
        .set_staged(worktree, Trusted, &[path.into()], true)
        .unwrap();
    backend.commit(worktree, Trusted, "One more").unwrap();
    assert_eq!(read(replaced), before[0]);
}

pub(super) fn changed_paths_are_those_of_every_commit_asked_for(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let mut commits = changes(backend, worktree).commits;
    commits.retain(|commit| !commit.merge);
    let shas: Vec<_> = commits.iter().map(|commit| &*commit.sha).collect();
    let read = |shas: &[&str]| backend.changed_paths(worktree, Trusted, shas).unwrap();
    let files = shas.iter().map(|sha| files_in(backend, worktree, sha));
    let files = files.flat_map(|files| files.to_vec());
    assert_eq!(read(&shas), files.map(|file| file.path).collect());
    assert!(read(&[]).is_empty(), "it read a commit it wasn't asked for");
}

pub(super) fn each_line_is_from_the_commit_that_last_changed_it(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let path = Path::new("blamed.txt");
    let commit = |text: &str| {
        backend.write_file(worktree, path, text.as_bytes()).unwrap();
        backend
            .set_staged(worktree, Trusted, &[path.into()], true)
            .unwrap();
        let allowed = changes(backend, worktree).can_commit();
        let committed = backend.commit(worktree, Trusted, text);
        let newest = || changes(backend, worktree).commits[0].sha.to_string();
        as_ruled(committed, allowed, "committing").then(newest)
    };
    let Some(first) = commit("one\ntwo\n") else {
        return;
    };
    let second = commit("one\nTWO\nthree").unwrap();
    let blame = |commit: &str, since: Option<&str>, trust| {
        let file = Blamed {
            commit: commit.into(),
            path: path.into(),
            since: since.map(Into::into),
        };
        let blame = backend.blame(worktree, trust, &file).unwrap();
        let line = |index| Some(blame.line(index)?.sha.to_string());
        (0..blame.line_count()).map(line).collect::<Vec<_>>()
    };
    let (one, two) = (Some(first.clone()), Some(second.clone()));
    let both = [one.clone(), two.clone(), two.clone()];
    assert_eq!(blame(&second, None, Trusted), both);
    assert_eq!(blame(&second, None, Trust::Restricted), both);
    assert_eq!(blame(&first, None, Trusted), [one.clone(), one]);
    let since_first = [None, two.clone(), two];
    assert_eq!(blame(&second, Some(&first), Trusted), since_first);
    let missing = Blamed {
        commit: second,
        path: "never-there.txt".into(),
        since: None,
    };
    assert!(backend.blame(worktree, Trusted, &missing).is_err());
}

pub(super) fn the_history_has_every_commit_the_changes_list(
    backend: &dyn GitBackend,
    worktree: &Path,
) {
    let earlier = Earlier::up_to(usize::MAX);
    let listed = backend.changes(worktree, Trusted, earlier, None).unwrap();
    let history = backend.history(worktree, Trusted).unwrap();
    assert_eq!(history.first().map(|it| &it.sha), listed.head.as_ref());
    for commit in listed.commits.iter().chain(&listed.earlier) {
        let found = history.iter().find(|it| it.sha == commit.sha);
        let found = found.unwrap_or_else(|| panic!("it has no {}", commit.title));
        assert_eq!(
            (&found.author, &found.title, &found.description, found.merge),
            (
                &commit.author,
                &commit.title,
                &commit.description,
                commit.merge
            )
        );
    }
}
