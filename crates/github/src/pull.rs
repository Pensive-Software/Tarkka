//! A pull request the way the list shows it, from GitHub's answer.

use std::cmp::Reverse;

use anyhow::Result;
use jiff::Timestamp;
use model::{Check, ForgeId, Label, PullRequestSummary, Review, Verdict};
use serde::{Deserialize, de::IgnoredAny};

use crate::{
    api::Api,
    checks::{self, RollupAnswer},
    pages::NodesAnswer,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PullRequestSummaryAnswer {
    id: String,
    number: usize,
    url: String,
    title: String,
    author: Option<ActorAnswer>,
    is_draft: bool,
    base_ref_name: String,
    base_ref_oid: String,
    head_ref_name: String,
    head_ref_oid: String,
    additions: usize,
    deletions: usize,
    changed_files: usize,
    files: Option<NodesAnswer<FileAnswer>>,
    labels: Option<NodesAnswer<LabelAnswer>>,
    updated_at: Timestamp,
    mergeable: String,
    viewer_latest_review_request: Option<IgnoredAny>,
    latest_reviews: Option<NodesAnswer<LatestReviewAnswer>>,
    latest_opinionated_reviews: Option<NodesAnswer<LatestReviewAnswer>>,
    stack: Option<StackAnswer>,
    commits: NodesAnswer<PullRequestCommitAnswer>,
    status_check_rollup: Option<RollupAnswer>,
}

/// Who did something. GitHub gives none for an account that was deleted.
#[derive(Deserialize)]
pub(crate) struct ActorAnswer {
    #[serde(rename = "__typename")]
    kind: String,
    login: String,
}

#[derive(Deserialize)]
struct FileAnswer {
    path: String,
}

#[derive(Deserialize)]
struct LabelAnswer {
    name: String,
    /// Six hexadecimal digits.
    color: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LatestReviewAnswer {
    author: Option<ActorAnswer>,
    state: ReviewStateAnswer,
    submitted_at: Option<Timestamp>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum ReviewStateAnswer {
    Approved,
    ChangesRequested,
    Dismissed,
    /// Not sent yet, so only its author sees it.
    Pending,
    #[serde(other)]
    Commented,
}

#[derive(Deserialize)]
struct StackAnswer {
    entries: NodesAnswer<StackEntryAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StackEntryAnswer {
    position: usize,
    pull_request: Option<StackedAnswer>,
}

#[derive(Deserialize)]
struct StackedAnswer {
    number: usize,
    state: String,
}

#[derive(Deserialize)]
struct PullRequestCommitAnswer {
    commit: CommitAnswer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitAnswer {
    committed_date: Timestamp,
    check_suites: Option<NodesAnswer<FirstCheckSuiteAnswer>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FirstCheckSuiteAnswer {
    created_at: Timestamp,
}

/// What to read of whoever wrote something, for an [`ActorAnswer`].
pub(crate) const AUTHOR: &str = "author { __typename login avatarUrl(size: 80) }";

/// What to read of a pull request, for a [`PullRequestSummaryAnswer`].
pub(crate) fn fields() -> String {
    let checks = checks::fields();
    let reviews = format!("nodes {{ {AUTHOR} state submittedAt }}");
    format!(
        "id number url title {AUTHOR} isDraft
        baseRefName baseRefOid headRefName headRefOid additions deletions changedFiles
        files(first: 100) {{ nodes {{ path }} }}
        labels(first: 100) {{ nodes {{ name color }} }}
        updatedAt mergeable viewerLatestReviewRequest {{ id }}
        latestReviews(first: 100) {{ {reviews} }}
        latestOpinionatedReviews(first: 100) {{ {reviews} }}
        stack {{ entries(first: 100) {{ nodes {{ position pullRequest {{ number state }} }} }} }}
        commits(last: 1) {{
            nodes {{ commit {{ committedDate checkSuites(first: 1) {{ nodes {{ createdAt }} }} }} }}
        }}
        statusCheckRollup {{ {checks} }}"
    )
}

impl PullRequestSummaryAnswer {
    /// The pull request, and the checks it counts.
    pub(crate) fn read(self, api: &Api) -> Result<(PullRequestSummary, Vec<Check>)> {
        let checks = checks::read(api, self.status_check_rollup)?;
        let newest = self.commits.into_iter().next();
        let pull = PullRequestSummary {
            id: ForgeId(self.id),
            number: self.number,
            url: self.url,
            title: self.title.into(),
            author: login(self.author).into(),
            draft: self.is_draft,
            base: self.base_ref_name.into(),
            base_commit: self.base_ref_oid,
            head: self.head_ref_name.into(),
            head_commit: self.head_ref_oid,
            head_ref: format!("refs/pull/{}/head", self.number),
            added: self.additions,
            removed: self.deletions,
            files: self.changed_files,
            paths: (self.files.into_iter().flatten())
                .map(|file| file.path.into())
                .collect(),
            labels: (self.labels.into_iter().flatten())
                .map(|label| Label {
                    color: color(&label.color),
                    name: label.name.into(),
                })
                .collect(),
            updated: self.updated_at.into(),
            pushed: newest
                .map_or(self.updated_at, |node| node.commit.pushed())
                .into(),
            checks: checks.iter().collect(),
            conflicts: self.mergeable == "CONFLICTING",
            reviews: reviews(self.latest_reviews, self.latest_opinionated_reviews),
            wants_you: self.viewer_latest_review_request.is_some(),
            stack: self.stack.map(StackAnswer::open).unwrap_or_default(),
        };
        Ok((pull, checks))
    }
}

impl CommitAnswer {
    /// GitHub no longer says when a commit was pushed. It starts the first checks right then, and
    /// that's later than the commit when it was made long before.
    fn pushed(self) -> Timestamp {
        let checked = self.check_suites.into_iter().flatten();
        let checked = checked.map(|suite| suite.created_at).min();
        self.committed_date
            .max(checked.unwrap_or(self.committed_date))
    }
}

impl StackAnswer {
    fn open(self) -> Vec<usize> {
        let mut entries: Vec<_> = self.entries.into_iter().collect();
        entries.sort_by_key(|entry| entry.position);
        let pulls = entries.into_iter().filter_map(|entry| entry.pull_request);
        let open = pulls.filter(|pull| pull.state == "OPEN");
        open.map(|pull| pull.number).collect()
    }
}

/// Each reviewer's latest review. One who approved or asked for changes stands by that when they
/// only comment later, as on GitHub, so `latest` gives the time and `opinions` the verdict. GitHub
/// leaves whoever was asked to review again out of `latest`.
fn reviews(
    latest: Option<NodesAnswer<LatestReviewAnswer>>,
    opinions: Option<NodesAnswer<LatestReviewAnswer>>,
) -> Vec<Review> {
    let mut reviews: Vec<Review> = Vec::new();
    for node in latest.into_iter().chain(opinions).flatten() {
        let (Some(verdict), Some(at)) = (node.state.verdict(), node.submitted_at) else {
            continue;
        };
        let by = login(node.author);
        match reviews.iter_mut().find(|review| review.by == by) {
            Some(review) => review.verdict = verdict,
            None => reviews.push(Review {
                by: by.into(),
                verdict,
                at: at.into(),
            }),
        }
    }
    reviews.sort_by_key(|review| Reverse(review.at));
    reviews
}

impl ReviewStateAnswer {
    /// `None` when it isn't sent.
    pub(crate) fn verdict(self) -> Option<Verdict> {
        match self {
            Self::Approved => Some(Verdict::Approved),
            Self::ChangesRequested => Some(Verdict::ChangesRequested),
            Self::Dismissed => Some(Verdict::Dismissed),
            Self::Commented => Some(Verdict::Commented),
            Self::Pending => None,
        }
    }
}

impl ActorAnswer {
    pub(crate) fn is_bot(&self) -> bool {
        self.kind == "Bot"
    }
}

/// The name `actor` goes by, or the one GitHub shows for a deleted account.
pub(crate) fn login(actor: Option<ActorAnswer>) -> String {
    actor.map_or_else(|| "ghost".into(), |actor| actor.login)
}

fn color(digits: &str) -> [u8; 3] {
    let color = u32::from_str_radix(digits, 16).unwrap_or_default();
    let [_, red, green, blue] = color.to_be_bytes();
    [red, green, blue]
}
