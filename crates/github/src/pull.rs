//! A pull request the way the list shows it, from GitHub's answer.

use std::cmp::Reverse;

use anyhow::Result;
use jiff::Timestamp;
use model::{
    ChangedPaths, Check, Checks, ForgeId, Label, PullRequestState, PullRequestSummary, Review,
    Verdict,
};
use serde::{Deserialize, de::IgnoredAny};

use crate::{
    api::Api,
    checks::{self, RollupAnswer},
    merge::RULES,
    merge_queue::QUEUE,
    mergeable::STATE,
    pages::NodesAnswer,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PullRequestSummaryAnswer {
    #[serde(flatten)]
    brief: BriefAnswer,
    files: Option<NodesAnswer<FileAnswer>>,
    labels: Option<NodesAnswer<LabelAnswer>>,
    mergeable: String,
    viewer_latest_review_request: Option<IgnoredAny>,
    latest_reviews: Option<NodesAnswer<LatestReviewAnswer>>,
    latest_opinionated_reviews: Option<NodesAnswer<LatestReviewAnswer>>,
    stack: Option<StackAnswer<StackedAnswer>>,
    commits: NodesAnswer<PullRequestCommitAnswer>,
    status_check_rollup: Option<RollupAnswer>,
}

/// What GitHub gives of a pull request without looking anything else up.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BriefAnswer {
    id: String,
    number: usize,
    url: String,
    title: String,
    author: Option<ActorAnswer>,
    state: StateAnswer,
    is_draft: bool,
    base_ref_name: String,
    base_ref_oid: String,
    head_ref_name: String,
    head_ref_oid: String,
    additions: usize,
    deletions: usize,
    changed_files: usize,
    updated_at: Timestamp,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum StateAnswer {
    Open,
    Merged,
    Closed,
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
pub(crate) struct StackAnswer<T> {
    entries: NodesAnswer<StackEntryAnswer<T>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StackEntryAnswer<T> {
    position: usize,
    pull_request: Option<T>,
}

#[derive(Deserialize)]
struct StackedAnswer {
    number: usize,
    state: StateAnswer,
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

/// What to read of a pull request, for a [`BriefAnswer`].
pub(crate) fn brief_fields() -> String {
    format!(
        "id number url title {AUTHOR} state isDraft baseRefName baseRefOid headRefName headRefOid
        additions deletions changedFiles updatedAt"
    )
}

/// What to read of the stack a pull request is in, for a [`StackAnswer`] of `stacked`.
pub(crate) fn stack_of(stacked: &str) -> String {
    format!(
        "stack {{ entries(first: 100) {{ nodes {{ position pullRequest {{ {stacked} }} }} }} }}"
    )
}

/// What to read of everything in its stack, for a [`StackAnswer`] of [`crate::mergeable::InStackAnswer`].
pub(crate) fn whole_stack() -> String {
    let stacked = format!("{} {STATE} {QUEUE} {RULES}", brief_fields());
    format!("wholeStack: {}", stack_of(&stacked))
}

/// What to read of a pull request, for a [`PullRequestSummaryAnswer`]. `required_by` is its number, to
/// know which checks it needs.
pub(crate) fn fields(required_by: Option<usize>) -> String {
    let brief = brief_fields();
    let stack = stack_of("number state");
    let checks = checks::fields(required_by);
    let reviews = format!("nodes {{ {AUTHOR} state submittedAt }}");
    format!(
        "{brief}
        files(first: 100) {{ nodes {{ path }} }}
        labels(first: 100) {{ nodes {{ name color }} }}
        mergeable viewerLatestReviewRequest {{ id }}
        latestReviews(first: 100) {{ {reviews} }}
        latestOpinionatedReviews(first: 100) {{ {reviews} }}
        {stack}
        commits(last: 1) {{
            nodes {{ commit {{ committedDate checkSuites(first: 1) {{ nodes {{ createdAt }} }} }} }}
        }}
        statusCheckRollup {{ {checks} }}"
    )
}

impl PullRequestSummaryAnswer {
    /// The pull request, and the checks it counts. `required_by` is what its [`fields`] had.
    pub(crate) fn read(
        self,
        api: &Api,
        required_by: Option<usize>,
    ) -> Result<(PullRequestSummary, Vec<Check>)> {
        let checks = checks::read(api, self.status_check_rollup, required_by)?;
        let newest = self.commits.into_iter().next();
        let brief = self.brief.read();
        let pull = PullRequestSummary {
            paths: (self.files.into_iter().flatten())
                .map(|file| file.path.into())
                .collect(),
            labels: (self.labels.into_iter().flatten())
                .map(|label| Label {
                    color: color(&label.color),
                    name: label.name.into(),
                })
                .collect(),
            pushed: newest.map_or(brief.updated, |node| node.commit.pushed().into()),
            checks: checks.iter().collect(),
            conflicts: self.mergeable == "CONFLICTING",
            reviews: reviews(self.latest_reviews, self.latest_opinionated_reviews),
            wants_you: self.viewer_latest_review_request.is_some(),
            stack: (self.stack.into_iter().flat_map(StackAnswer::in_order))
                .filter(|pull| pull.state == StateAnswer::Open)
                .map(|pull| pull.number)
                .collect(),
            ..brief
        };
        Ok((pull, checks))
    }
}

impl BriefAnswer {
    pub(crate) fn read(self) -> PullRequestSummary {
        PullRequestSummary {
            id: ForgeId(self.id),
            number: self.number,
            url: self.url,
            title: self.title.into(),
            author: login(self.author).into(),
            state: match self.state {
                StateAnswer::Open => PullRequestState::Open,
                StateAnswer::Merged => PullRequestState::Merged,
                StateAnswer::Closed => PullRequestState::Closed,
            },
            draft: self.is_draft,
            base: self.base_ref_name.into(),
            base_commit: self.base_ref_oid,
            head: self.head_ref_name.into(),
            head_commit: self.head_ref_oid,
            head_ref: format!("refs/pull/{}/head", self.number),
            added: self.additions,
            removed: self.deletions,
            files: self.changed_files,
            paths: ChangedPaths::default(),
            labels: Vec::new(),
            updated: self.updated_at.into(),
            pushed: self.updated_at.into(),
            checks: Checks::default(),
            conflicts: false,
            reviews: Vec::new(),
            wants_you: false,
            stack: Vec::new(),
        }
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

impl<T> StackAnswer<T> {
    /// From the one that merges first.
    pub(crate) fn in_order(self) -> impl Iterator<Item = T> {
        let mut entries: Vec<_> = self.entries.into_iter().collect();
        entries.sort_by_key(|entry| entry.position);
        entries.into_iter().filter_map(|entry| entry.pull_request)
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
