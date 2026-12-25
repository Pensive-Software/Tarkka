use super::*;
use crate::{
    PROJECT_FILE, PROJECT_THEMES,
    fixtures::{
        DOTFILES_ROOT, LANGUAGE_SAMPLE, SYNTAX_SAMPLE, TARKKA_ROOT, WORK_SETUP, contract, icon,
        repositories, work_setup, work_setup_commits,
    },
};

const HARBOR_ROOT: &str = "~/code/harbor";

fn roots() -> Vec<PathBuf> {
    repositories()
        .into_iter()
        .map(|(repository, _)| repository.root)
        .collect()
}

crate::git_contract!(keeps_the_git_contract, |check| {
    check(&FakeGit::default(), Path::new(TARKKA_ROOT));
});

// The sample the Merge mocks are drawn from: a conflicted file, a staged rename and the rest,
// partway through a merge.
crate::git_contract!(keeps_the_git_contract_mid_merge, |check| {
    check(&FakeGit::default(), Path::new(HARBOR_ROOT));
});

/// Harbor's merge, committed once its conflicted file is staged.
#[test]
fn keeps_the_contract_for_a_merge_commit() {
    let (git, harbor) = (FakeGit::default(), Path::new(HARBOR_ROOT));
    let changes = git
        .changes(harbor, Trust::Trusted, Earlier::up_to(0), None)
        .unwrap();
    let conflicted = changes
        .uncommitted
        .iter()
        .filter(|file| file.is_conflicted());
    let conflicted: Vec<_> = conflicted.map(|file| file.path.clone()).collect();
    git.set_staged(harbor, Trust::Trusted, &conflicted, true)
        .unwrap();
    git.commit(harbor, Trust::Trusted, "Merge the other branch")
        .unwrap();
    contract::git::merge_commit(&git, harbor);
}

#[test]
fn keeps_the_contract_for_a_merge_that_stops() {
    let (git, dotfiles) = (FakeGit::default(), Path::new(DOTFILES_ROOT));
    let zshrc = [PathBuf::from(".zshrc")];
    git.discard(dotfiles, Trust::Trusted, &zshrc, "one is enough")
        .unwrap();
    git.bring_in_icon(dotfiles);
    let files = [work_setup(), vec![icon()]].concat();
    contract::git::a_merge_that_stops(&git, dotfiles, WORK_SETUP, &files);
}

#[test]
fn keeps_the_contract_for_a_rebase_that_stops_twice() {
    let (git, dotfiles) = (FakeGit::default(), Path::new(DOTFILES_ROOT));
    let commits = work_setup_commits();
    git.diverge(dotfiles, commits.clone());
    contract::git::a_rebase_that_stops_twice(&git, dotfiles, "main", &commits);
}

#[test]
fn keeps_the_contract_for_a_rebase_git_refuses_to_go_on_with() {
    let (git, dotfiles) = (FakeGit::default(), Path::new(DOTFILES_ROOT));
    contract::git::a_rebase_refused_partway(&git, dotfiles, |commits| {
        git.diverge(dotfiles, commits);
    });
}

#[test]
fn keeps_the_table_of_states() {
    contract::git::states(&mut |state, check| {
        let (git, worktree) = FakeGit::in_state(state);
        check(&git, &worktree);
    });
}

#[test]
fn every_sample_project_has_changes_with_versions() {
    let git = FakeGit::default();
    for root in roots() {
        let changes = git
            .changes(&root, Trust::Trusted, Earlier::up_to(0), None)
            .unwrap();
        let name = root.display();
        assert!(!changes.uncommitted.is_empty(), "{name} has no files");
        assert!(!changes.commits.is_empty(), "{name} has no commits");
        let uncommitted = changes
            .uncommitted
            .iter()
            .map(|file| (Source::Uncommitted, file));
        let committed = changes.commits.iter().flat_map(|commit| {
            let source = Source::Commit(commit.sha.clone());
            commit.files.iter().map(move |file| (source.clone(), file))
        });
        for (source, file) in uncommitted.chain(committed) {
            git.file_versions(&root, Trust::Trusted, &source, &file.into())
                .unwrap();
        }
    }
}

#[test]
fn every_file_read_is_listed_but_the_editor_samples() {
    for git in [FakeGit::default(), FakeGit::clean()] {
        let worktrees = repositories()
            .into_iter()
            .flat_map(|(repository, _)| repository.worktrees);
        for worktree in worktrees.map(|worktree| worktree.path) {
            let listed = git.files(&worktree, Trust::Trusted).unwrap().files;
            let may_read = |path: &Path| {
                listed.iter().any(|it| it == path)
                    || changes::editor_sample(&worktree, path).is_some()
            };
            for path in paths_read(&git, &worktree) {
                let place = format!("{} in {}", path.display(), worktree.display());
                let read = git.read_file(&worktree, &path).unwrap();
                assert!(read == Version::Missing || may_read(&path), "read {place}");
                let file = ChangedFile {
                    path: path.clone(),
                    renamed_from: None,
                };
                if let Ok(FileVersions { new, .. }) =
                    git.file_versions(&worktree, Trust::Trusted, &Source::Uncommitted, &file)
                {
                    assert!(
                        new == Version::Missing || may_read(&path),
                        "versions {place}"
                    );
                }
            }
            let themes = git
                .toml_files(&worktree, Path::new(PROJECT_THEMES))
                .unwrap();
            for theme in themes {
                let path = Path::new(PROJECT_THEMES).join(format!("{}.toml", theme.name));
                assert!(may_read(&path), "theme {}", path.display());
            }
        }
    }
}

/// Every path Tarkka reads in `worktree`'s sample: each changed file at both its paths, the
/// project file and the editor samples.
fn paths_read(git: &FakeGit, worktree: &Path) -> Vec<PathBuf> {
    let changes = git
        .changes(worktree, Trust::Trusted, Earlier::up_to(usize::MAX), None)
        .unwrap();
    let committed = changes.commits.iter().flat_map(|it| it.files.iter());
    let changed = changes.uncommitted.iter().chain(committed);
    let at_both = changed.flat_map(|file| [Some(&file.path), file.renamed_from.as_ref()]);
    let fixed = [PROJECT_FILE, SYNTAX_SAMPLE, LANGUAGE_SAMPLE].map(PathBuf::from);
    at_both.flatten().cloned().chain(fixed).collect()
}
