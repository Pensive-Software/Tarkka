use super::*;

#[test]
fn versions_compare_by_number_and_drop_a_zero_patch() {
    let release = GitVersion::new(2, 36, 0);
    assert!(GitVersion::new(2, 9, 5) < release);
    assert!(GitVersion::new(2, 36, 1) > release);
    assert_eq!(release.to_string(), "2.36");
    assert_eq!(GitVersion::new(2, 34, 1).to_string(), "2.34.1");
}

#[test]
fn a_broken_git_quotes_the_first_line_of_its_error_cut_short() {
    let broken = |reason: &str| GitProblem::Broken {
        path: "/usr/bin/git".into(),
        reason: reason.into(),
    };
    let first = "xcrun: error: invalid active developer path.";
    let detail = broken(&format!("\n{first}\nsecond line"))
        .detail(Platform::MacOs)
        .text;
    assert!(detail.contains(first), "{detail}");
    assert!(!detail.contains("second line"), "{detail}");
    let detail = broken(&"x".repeat(500)).detail(Platform::MacOs).text;
    assert!(
        detail.contains(&format!("{}…", "x".repeat(120))),
        "{detail}"
    );
    assert!(!detail.contains(&"x".repeat(121)), "{detail}");
}

#[test]
fn a_failure_caused_by_git_keeps_its_fixes() {
    let problem = GitProblem::Missing;
    let error = anyhow::Error::from(problem.clone()).context("reading the branch");
    let detail = Notice::failed("Couldn't read changes", Origin::Git, &error)
        .detail
        .expect("a failure has a detail");
    assert_eq!(detail.fixes, problem.detail(Platform::CURRENT).fixes);
}
