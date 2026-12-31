use super::*;

fn commits(shas: &[&str]) -> Vec<Commit> {
    let commit = |sha: &&str| Commit {
        sha: (*sha).to_owned().into(),
        author: "Sam Doe".into(),
        title: "Hold boats".into(),
        description: None,
        pushed: true,
        merge: false,
    };
    shas.iter().map(commit).collect()
}

/// What's left of a history read at `c`, for a branch that lists `own` and then `earlier`.
fn unlisted(own: &[&str], earlier: &[&str]) -> Vec<String> {
    let changes = Changes {
        head: Some(own[0].to_owned().into()),
        commits: commits(own),
        earlier: commits(earlier),
        ..Changes::default()
    };
    let history = History::new(commits(&["c", "b", "a", "z", "y", "x"]));
    let unlisted = history.unlisted(&changes);
    unlisted.map(|commit| commit.sha.to_string()).collect()
}

#[test]
fn a_branch_goes_on_with_what_its_changes_dont_list() {
    assert_eq!(unlisted(&["c", "b"], &["z"]), ["a", "y", "x"]);
}

#[test]
fn a_commit_thats_gone_isnt_listed_before_the_history_is_read_again() {
    assert_eq!(unlisted(&["amended", "b", "a"], &["z"]), ["y", "x"]);
    assert_eq!(unlisted(&["b", "a"], &["z"]), ["y", "x"], "it was undone");
    assert!(unlisted(&["elsewhere"], &["unknown"]).is_empty());
}
