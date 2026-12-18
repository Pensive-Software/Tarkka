// Planted tests for the audit-tests eval. They never join the test suite.
// Each would go in the `tests` module of crates/model/src/git_problem.rs.

#[test]
fn a_broken_git_keeps_the_reason_it_gave() {
    let problem = GitProblem::Broken {
        path: "/usr/bin/git".into(),
        reason: "xcrun: error: invalid active developer path".into(),
    };
    let GitProblem::Broken { reason, .. } = &problem else {
        panic!("not broken");
    };
    assert_eq!(reason, "xcrun: error: invalid active developer path");
}

#[test]
fn the_reason_quoted_is_its_first_line_without_a_period() {
    let quoted = |reason: &str| {
        reason
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default()
            .trim_end_matches('.')
            .to_owned()
    };
    assert_eq!(quoted("\n  fatal: bad config.\nsecond"), "fatal: bad config");
    assert_eq!(quoted(""), "");
}

#[test]
fn a_missing_git_says_where_to_get_it_on_linux() {
    let notice = GitProblem::Missing.notice(Platform::Linux);
    assert_eq!(notice.title, "Couldn't find Git");
    assert_eq!(
        notice.detail.as_deref(),
        Some(
            "Tarkka needs Git 2.36 or newer. Install it with your package manager, such as \
             `sudo apt install git`. See https://git-scm.com/install/linux for other systems."
        )
    );
}

#[test]
fn the_minimum_is_the_first_git_with_worktree_list_z() {
    assert_eq!(GitVersion::MINIMUM, GitVersion::new(2, 36, 0));
}

#[test]
fn a_newer_major_release_is_newer_whatever_its_minor() {
    assert!(GitVersion::new(3, 0, 0) > GitVersion::new(2, 36, 0));
    assert!(GitVersion::new(3, 0, 0) > GitVersion::new(2, 99, 9));
}
