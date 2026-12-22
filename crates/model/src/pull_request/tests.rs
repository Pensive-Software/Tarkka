use std::time::Duration;

use super::*;
use crate::fixtures;

fn reviewed(verdicts: &[Verdict]) -> PullRequest {
    let mut pull = fixtures::pull_requests::busy().open.remove(0);
    pull.reviews = verdicts
        .iter()
        .map(|&verdict| Review {
            by: "tove".into(),
            verdict,
            at: pull.pushed,
        })
        .collect();
    pull
}

#[test]
fn requested_changes_outweigh_an_approval() {
    let pull = reviewed(&[Verdict::Approved, Verdict::ChangesRequested]);
    assert_eq!(pull.verdict(), Some(Verdict::ChangesRequested));
}

#[test]
fn an_approval_outweighs_a_comment() {
    let pull = reviewed(&[Verdict::Commented, Verdict::Approved]);
    assert_eq!(pull.verdict(), Some(Verdict::Approved));
    assert_eq!(reviewed(&[]).verdict(), None);
}

#[test]
fn only_commits_after_the_newest_review_count_as_new() {
    let mut pull = reviewed(&[Verdict::ChangesRequested]);
    assert!(!pull.pushed_since_review());
    pull.pushed += Duration::from_secs(1);
    assert!(pull.pushed_since_review());
    assert!(!reviewed(&[]).pushed_since_review());
}

#[test]
fn a_stack_starts_with_the_one_that_merges_first() {
    let pulls = fixtures::pull_requests::small();
    assert_eq!(pulls.stack(27), Some(&[26, 27][..]));
    assert_eq!(pulls.stack(24), None);
}
