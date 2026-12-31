use std::time::Duration;

use super::*;
use crate::fixtures;

fn reviewed(verdicts: &[Verdict]) -> PullRequestSummary {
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

fn part(me: &str, pulls: Vec<PullRequestSummary>) -> PullRequestPart {
    PullRequestPart {
        me: me.to_string().into(),
        total: pulls.len(),
        pulls,
        next: None,
    }
}

fn numbers(pulls: &[PullRequestSummary]) -> Vec<usize> {
    pulls.iter().map(|pull| pull.number).collect()
}

#[test]
fn the_first_part_again_brings_what_was_updated_while_the_rest_were_read() {
    let mut open = fixtures::pull_requests::small().open;
    let mut missed = open.pop().unwrap();
    let last = open.split_off(3);
    let mut moved = open[2].clone();
    let first = open[0].clone();
    let mut pulls = PullRequests::default();
    pulls.add(part("vera", open));
    pulls.add(part("vera", last));
    moved.updated = first.updated + Duration::from_secs(1);
    moved.title = "Keep the moths away too".into();
    missed.updated = first.updated + Duration::from_secs(2);
    pulls.add(part("vera", vec![missed, moved, first]));
    assert_eq!(numbers(&pulls.open), [19, 24, 27, 26, 21]);
    assert_eq!(pulls.get(24).unwrap().title, "Keep the moths away too");
}

#[test]
fn nearby_ones_share_a_file_with_the_branch_and_are_someone_elses() {
    let changing = |index: usize, author: &'static str, paths: &[&str]| {
        let mut pull = fixtures::pull_requests::small().open.remove(index);
        pull.author = author.into();
        pull.paths = paths.iter().map(PathBuf::from).collect();
        pull
    };
    let one = changing(0, "amal", &["a.rs", "b.rs"]);
    let elsewhere = changing(1, "amal", &["z.rs"]);
    let own = changing(2, "vera", &["b.rs", "c.rs"]);
    let two = changing(3, "noor", &["a.rs", "b.rs", "c.rs"]);
    let mut pulls = PullRequests::default();
    pulls.add(part("vera", vec![one.clone(), elsewhere, own]));
    pulls.add(part("vera", vec![two.clone()]));
    let files = ["b.rs", "c.rs"].map(PathBuf::from).into();
    assert_eq!(
        pulls.nearby(&files),
        [(&two, Path::new("b.rs")), (&one, Path::new("b.rs"))]
    );
}

#[test]
fn new_commits_have_an_author_and_a_count_when_those_are_known() {
    let mut full = fixtures::pull_requests::discussed();
    let commit = |sha: &str, author: &str| CommitOnForge {
        sha: sha.into(),
        author: author.to_string().into(),
    };
    let new = |count, by: Option<&str>| {
        let by = by.map(|by| by.to_string().into());
        Some(NewCommits { count, by })
    };
    full.commits = vec![
        commit("a", "noor"),
        commit("b", "leif"),
        commit("c", "leif"),
    ];
    full.pull.head_commit = "c".into();
    assert_eq!(full.since("c"), None);
    assert_eq!(full.since("a"), new(Some(2), Some("leif")));
    full.commits[1].author = "noor".into();
    assert_eq!(full.since("a"), new(Some(2), None));
    full.me = "leif".into();
    assert_eq!(full.since("b"), new(Some(1), None));
    // After a force push, the commit that was read isn't in the pull request anymore.
    assert_eq!(full.since("z"), new(None, None));
}

#[test]
fn those_under_it_merge_with_it_at_once() {
    let mut full = fixtures::pull_requests::discussed();
    fixtures::pull_requests::stack(&mut full);
    full.merge(fixtures::as_of());
    let merged = full.stack.iter().take_while(|pull| pull.number != 421);
    let mut states = merged.map(|pull| pull.state);
    assert!(states.all(|state| state == PullRequestState::Merged));
    assert_eq!(full.stack.last().unwrap().state, PullRequestState::Open);
}

#[test]
fn a_change_leaves_the_queue_to_those_who_may() {
    let mut full = fixtures::pull_requests::discussed();
    full.enqueue();
    full.change(StateChange::ConvertToDraft);
    let mut without = full.clone();
    without.can = vec![StateChange::MarkReady, StateChange::Close];
    full.change(StateChange::MarkReady);
    without.change(StateChange::MarkReady);
    assert_eq!(full.can, [StateChange::LeaveQueue, StateChange::Close]);
    assert_eq!(without.can, [StateChange::Close]);
}

#[test]
fn a_closed_one_isn_t_in_the_queue() {
    let mut full = fixtures::pull_requests::discussed();
    full.enqueue();
    full.change(StateChange::Close);
    assert_eq!(full.queued(), None);
}
