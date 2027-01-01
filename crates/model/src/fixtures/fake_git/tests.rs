use super::*;
use crate::fixtures::{
    DOTFILES_ROOT, TARKKA_ROOT, WORK_SETUP, contract, icon, work_setup, work_setup_commits,
};

const HARBOR_ROOT: &str = "~/code/harbor";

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
    git.bring_in(dotfiles, vec![icon()]);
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
fn keeps_the_contract_for_a_pull_request() {
    let text = |text: &str| Version::Text(text.into());
    let commits = PullRequestCommits {
        remote: "github.com/ferry/ferry".into(),
        base: "ba5e".repeat(10),
        head: "4ead".repeat(10),
        head_ref: "refs/pull/7/head".into(),
    };
    let base = [
        ("edited", "a\n"),
        ("moved from", "same\n"),
        ("removed", "gone\n"),
    ];
    let head = [
        ("added", "new\n"),
        ("edited", "b\n"),
        ("moved to", "same\n"),
    ];
    let tree = |files: [(&str, &str); 3]| files.map(|(path, it)| (path.into(), text(it))).into();
    let git = FakeGit::default();
    git.offer(commits.clone(), tree(base), tree(head));
    contract::git::a_pull_request_is_downloaded_and_read(&git, Path::new(TARKKA_ROOT), &commits);
}

#[test]
fn keeps_the_table_of_states() {
    contract::git::states(&|state, check| {
        let (git, worktree) = FakeGit::in_state(state);
        check(&git, &worktree);
    });
}

#[test]
fn keeps_the_contract_for_conflicts_a_stash_left() {
    for keeps in [
        contract::git::a_stashs_conflicts_are_settled_and_ended,
        contract::git::committing_ends_a_stashs_conflicts,
    ] {
        let (git, worktree) = FakeGit::in_state(State::StashPopConflicts);
        keeps(&git, &worktree);
    }
}

#[test]
fn keeps_the_contract_for_a_revert() {
    for keeps in [
        contract::git::a_revert_is_staged_and_taken_back,
        contract::git::a_revert_that_conflicts_is_taken_back,
        contract::git::a_revert_that_conflicts_is_ended,
    ] {
        let (git, worktree) = FakeGit::in_state(State::Clean);
        keeps(&git, &worktree);
    }
}

#[test]
fn keeps_the_contract_for_a_cherry_pick() {
    for keeps in [
        contract::git::a_cherry_pick_is_committed,
        contract::git::a_cherry_pick_settled_to_nothing_ends,
    ] {
        let (git, worktree) = FakeGit::in_state(State::PickStopped);
        keeps(&git, &worktree);
    }
    let (git, worktree) = FakeGit::in_state(State::Clean);
    contract::git::a_run_of_cherry_picks_goes_on(&git, &worktree, |commits| {
        git.cherry_pick(&worktree, ("f.txt", "base\n"), commits);
    });
}

#[test]
fn keeps_the_contract_for_a_stash_that_conflicts() {
    for keeps in [
        contract::git::a_popped_stash_is_dropped_with_its_conflicts,
        contract::git::a_pop_says_when_a_new_file_was_left_out,
    ] {
        let (git, worktree) = FakeGit::in_state(State::Clean);
        keeps(&git, &worktree);
    }
}
