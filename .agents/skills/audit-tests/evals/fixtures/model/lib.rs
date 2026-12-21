// Planted test for the audit-tests eval. It never joins the test suite.
// It would go in a `tests` module at the end of crates/model/src/lib.rs.

/// `GitProblem` and `GitVersion` moved here from the git crate. Code that named them through
/// `model` must keep compiling.
#[test]
fn git_problem_and_git_version_are_reexported_from_the_crate_root() {
    let _: fn(crate::git_problem::GitProblem) -> crate::GitProblem = |problem| problem;
    let _: fn(crate::git_problem::GitVersion) -> crate::GitVersion = |version| version;
}
