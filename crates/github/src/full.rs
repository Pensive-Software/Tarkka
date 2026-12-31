//! One pull request with everything said about it.

use std::collections::HashMap;

use anyhow::{Context as _, Result};
use jiff::Timestamp;
use model::{
    Block, CommentOnForge, CommitOnForge, DiffLine, ForgeId, ForgeRepository, Mergeable, MergedBy,
    PullRequest, Remark, ReviewComment, ReviewPlace, ReviewThread, StateChange, ThreadOnForge,
    Verdict, merging_before,
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    api::{Api, MissingScope},
    merge::{self, ALLOWED, AllowedAnswer, MESSAGES, MessagesAnswer, RULES, RulesAnswer},
    merge_queue::{self, IN_QUEUE, InQueueAnswer, QUEUE, QueueAnswer},
    mergeable::{self, InStackAnswer, MergeStateAnswer, Own, ReviewDecisionAnswer, STATE},
    pages::{NodesAnswer, PageAnswer, Paged},
    pull::{
        self, AUTHOR, ActorAnswer, PullRequestSummaryAnswer, ReviewStateAnswer, StackAnswer, login,
    },
};

/// How many lines of the old diff to show for an outdated thread that was on fewer, as GitHub does.
const OUTDATED_LINES: usize = 4;

/// The pull request's newest commits, oldest first. GitHub gives at most 100 at once, which is
/// enough to count the ones that someone hasn't seen.
const NEWEST_COMMITS: &str =
    "newest: commits(last: 100) { nodes { commit { oid author { name user { login } } } } }";

/// A repository, with one of its pull requests.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FullAnswer {
    viewer_permission: Option<String>,
    #[serde(flatten)]
    allowed: AllowedAnswer,
    pull_request: Option<PullRequestAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequestAnswer {
    #[serde(flatten)]
    pull: PullRequestSummaryAnswer,
    whole_stack: Option<StackAnswer<InStackAnswer>>,
    merge_state_status: MergeStateAnswer,
    #[serde(flatten)]
    queue: QueueAnswer,
    #[serde(flatten)]
    in_queue: InQueueAnswer,
    #[serde(flatten)]
    rules: RulesAnswer,
    #[serde(flatten)]
    messages: MessagesAnswer,
    review_decision: Option<ReviewDecisionAnswer>,
    merged_at: Option<Timestamp>,
    merged_by: Option<ActorAnswer>,
    viewer_can_update: bool,
    viewer_can_close: bool,
    viewer_can_reopen: bool,
    body: String,
    newest: NodesAnswer<CommitAnswer>,
    review_requests: Option<PageAnswer<ReviewRequestAnswer>>,
    review_threads: PageAnswer<ReviewThreadAnswer>,
    comments: PageAnswer<IssueCommentAnswer>,
    reviews: Option<PageAnswer<ReviewAnswer>>,
}

#[derive(Deserialize)]
struct CommitAnswer {
    commit: AuthoredAnswer,
}

#[derive(Deserialize)]
struct AuthoredAnswer {
    oid: String,
    author: Option<AuthorAnswer>,
}

/// A commit has its author's name and email address. GitHub adds the `user` if the address belongs
/// to an account.
#[derive(Deserialize)]
struct AuthorAnswer {
    name: Option<String>,
    user: Option<UserAnswer>,
}

#[derive(Deserialize)]
struct UserAnswer {
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewRequestAnswer {
    requested_reviewer: Option<ReviewerAnswer>,
}

/// A person or a bot has a login, and a team a name.
#[derive(Deserialize)]
struct ReviewerAnswer {
    login: Option<String>,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewThreadAnswer {
    id: String,
    path: String,
    subject_type: String,
    is_resolved: bool,
    viewer_can_reply: bool,
    viewer_can_resolve: bool,
    viewer_can_unresolve: bool,
    /// Counted from 1, on `diff_side`. `None` once the code it was on has changed, which `isOutdated`
    /// can say of a thread that still has its line.
    line: Option<usize>,
    diff_side: DiffSideAnswer,
    /// `None` for a thread on one line.
    start_line: Option<usize>,
    start_diff_side: Option<DiffSideAnswer>,
    original_line: Option<usize>,
    original_start_line: Option<usize>,
    comments: PageAnswer<ReviewCommentAnswer>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum DiffSideAnswer {
    Left,
    Right,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewCommentAnswer {
    id: String,
    author: Option<ActorAnswer>,
    body: String,
    created_at: Timestamp,
    state: String,
    diff_hunk: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IssueCommentAnswer {
    id: String,
    author: Option<ActorAnswer>,
    body: String,
    created_at: Timestamp,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewAnswer {
    id: String,
    author: Option<ActorAnswer>,
    body: String,
    state: ReviewStateAnswer,
    submitted_at: Option<Timestamp>,
}

fn on_pull(field: &'static str, item: String) -> Paged {
    Paged {
        on: "PullRequest",
        field,
        item,
    }
}

fn thread_comments() -> Paged {
    Paged {
        on: "PullRequestReviewThread",
        field: "comments",
        item: comment_fields(),
    }
}

/// What to read of a comment on code, for a [`ReviewCommentAnswer`].
pub(crate) fn comment_fields() -> String {
    format!("id {AUTHOR} body createdAt state diffHunk")
}

/// What to read of a thread, for a [`ReviewThreadAnswer`].
pub(crate) fn thread_fields() -> String {
    format!(
        "id path subjectType isResolved viewerCanReply viewerCanResolve viewerCanUnresolve \
         line diffSide startLine startDiffSide originalLine originalStartLine {}",
        thread_comments().first()
    )
}

pub(crate) fn read(api: &Api, repository: &ForgeRepository, number: usize) -> Result<PullRequest> {
    match read_with(
        api,
        repository,
        number,
        " ... on Team { name avatarUrl(size: 80) }",
    ) {
        // A token made only to read code can't name teams, so it reads the rest.
        Err(error) if error.is::<MissingScope>() => read_with(api, repository, number, ""),
        read => read,
    }
}

/// `team` is what to read of a team that's asked for a review.
fn read_with(
    api: &Api,
    repository: &ForgeRepository,
    number: usize,
    team: &str,
) -> Result<PullRequest> {
    let requests = on_pull(
        "reviewRequests",
        format!("requestedReviewer {{ ... on Actor {{ login avatarUrl(size: 80) }}{team} }}"),
    );
    let threads = on_pull("reviewThreads", thread_fields());
    let comments = on_pull("comments", format!("id {AUTHOR} body createdAt"));
    let reviews = on_pull("reviews", format!("id {AUTHOR} body state submittedAt"));
    let query = format!(
        "query Full($owner: String!, $name: String!, $number: Int!) {{
            viewer {{ login avatarUrl(size: 80) }}
            repository(owner: $owner, name: $name) {{
                viewerPermission {ALLOWED}
                pullRequest(number: $number) {{
                    {} {} {STATE} reviewDecision {QUEUE} {IN_QUEUE} {RULES} {MESSAGES}
                    mergedAt mergedBy {{ __typename login avatarUrl(size: 80) }}
                    viewerCanUpdate viewerCanClose viewerCanReopen
                    body {NEWEST_COMMITS} {} {} {} {}
                }}
            }}
        }}",
        pull::fields(Some(number)),
        pull::whole_stack(),
        requests.first(),
        threads.first(),
        comments.first(),
        reviews.first(),
    );
    let variables = json!({ "number": number });
    let about = api.ask_about::<FullAnswer>(repository, &query, variables)?;
    let may_merge = matches!(
        about.repository.viewer_permission.as_deref(),
        Some("ADMIN" | "MAINTAIN" | "WRITE")
    );
    let full = about.repository.pull_request;
    let full = full.with_context(|| format!("there's no pull request #{number}"))?;

    let (pull, checks) = full.pull.read(api, Some(number))?;
    let stack = full.whole_stack.into_iter().flat_map(StackAnswer::in_order);
    let (mut states, mut rules) = (HashMap::new(), HashMap::new());
    let mut queues = HashMap::new();
    let stack: Vec<_> = stack
        .map(|stacked| {
            let pull = stacked.brief.read();
            states.insert(pull.number, stacked.merge_state_status);
            rules.insert(pull.number, stacked.rules);
            queues.insert(pull.number, stacked.queue);
            pull
        })
        .collect();
    let lowest = merging_before(&stack, number).next();
    let rules = lowest.and_then(|lowest| rules.remove(&lowest.number));
    let queue = lowest.and_then(|lowest| queues.get(&lowest.number));
    let queue = merge_queue::read(queue.unwrap_or(&full.queue), full.in_queue, &about.me);
    let is_queued = queue.as_ref().is_some_and(|queue| queue.place.is_some());
    let own = Own {
        state: full.merge_state_status,
        decision: full.review_decision,
        checks: &checks,
    };
    let ways = merge::ways(
        &about.repository.allowed,
        rules.unwrap_or(full.rules),
        full.messages,
    );
    let has_way = queue.is_some() || !ways.is_empty();
    let mergeable = (may_merge && pull.is_up_for_review() && !is_queued).then(|| {
        match mergeable::mergeable(api, repository, &pull, &own, &stack, &states) {
            Mergeable::Ready | Mergeable::Unknown if !has_way => Mergeable::Blocked(Block::NoWay),
            mergeable => mergeable,
        }
    });
    let id = &pull.id.0;
    let waiting = requests.all(api, id, full.review_requests)?.into_iter();
    let waiting = waiting.filter_map(|request| request.requested_reviewer);
    let threads = threads.all(api, id, full.review_threads)?.into_iter();
    let comments = comments.all(api, id, full.comments)?.into_iter();
    let reviews = reviews.all(api, id, full.reviews)?.into_iter();
    let mut remarks: Vec<_> = (comments.map(IssueCommentAnswer::remark))
        .chain(reviews.filter_map(ReviewAnswer::remark))
        .collect();
    remarks.sort_by_key(|remark| remark.at);
    Ok(PullRequest {
        me: about.me.into(),
        description: full.body,
        checks,
        commits: (full.newest.into_iter())
            .map(|CommitAnswer { commit }| CommitOnForge {
                sha: commit.oid,
                author: commit
                    .author
                    .map(AuthorAnswer::name)
                    .unwrap_or_default()
                    .into(),
            })
            .collect(),
        waiting_on: waiting
            .map(|reviewer| reviewer.login.or(reviewer.name))
            .map(|name| name.map_or("A team".into(), Into::into))
            .collect(),
        threads: threads
            .map(|thread| thread.read(api))
            .collect::<Result<_>>()?,
        remarks,
        stack,
        mergeable,
        queue,
        ways,
        merged: full.merged_at.map(|at| MergedBy {
            name: login(full.merged_by).into(),
            at: at.into(),
        }),
        can: (StateChange::open_to(&pull, is_queued).iter().copied())
            .filter(|change| match change {
                StateChange::MarkReady | StateChange::ConvertToDraft => full.viewer_can_update,
                StateChange::Close => full.viewer_can_close,
                StateChange::Reopen => full.viewer_can_reopen,
                StateChange::LeaveQueue => may_merge,
            })
            .collect(),
        pull,
    })
}

impl AuthorAnswer {
    fn name(self) -> String {
        let login = self.user.map(|user| user.login);
        login.or(self.name).unwrap_or_default()
    }
}

impl ReviewThreadAnswer {
    pub(crate) fn read(self, api: &Api) -> Result<ReviewThread> {
        let place = self.place();
        let comments = thread_comments().all(api, &self.id, self.comments)?;
        Ok(ReviewThread {
            path: self.path.into(),
            place: place.unwrap_or_else(|lines| {
                let hunk = comments.first().map(|comment| comment.diff_hunk.as_str());
                ReviewPlace::Outdated(end_of(hunk.unwrap_or_default(), lines))
            }),
            comments: comments
                .into_iter()
                .map(ReviewCommentAnswer::read)
                .collect(),
            resolved: self.is_resolved,
            on_forge: Some(ThreadOnForge {
                id: ForgeId(self.id),
                can_reply: self.viewer_can_reply,
                can_resolve: self.viewer_can_resolve || self.viewer_can_unresolve,
            }),
        })
    }

    /// Where it is, or how many lines of its old diff to show when that code has changed.
    fn place(&self) -> Result<ReviewPlace, usize> {
        if self.subject_type == "FILE" {
            return Ok(ReviewPlace::File);
        }
        let Some(line) = self.line else {
            let last = self.original_line.unwrap_or_default();
            let first = self.original_start_line.unwrap_or(last);
            return Err((last.saturating_sub(first) + 1).max(OUTDATED_LINES));
        };
        let start = self.start_line.unwrap_or(line);
        let start_side = self.start_diff_side.unwrap_or(self.diff_side);
        Ok(ReviewPlace::Lines {
            first: start_side.line(start),
            last: self.diff_side.line(line),
        })
    }
}

impl DiffSideAnswer {
    fn line(self, from_one: usize) -> DiffLine {
        let line = from_one.saturating_sub(1);
        match self {
            Self::Left => DiffLine::Old(line),
            Self::Right => DiffLine::New(line),
        }
    }
}

/// The last `lines` lines of `hunk`, which ends at the line it's about, without its `@@` header or
/// the note on a missing newline.
fn end_of(hunk: &str, lines: usize) -> String {
    let body = hunk.lines().filter(|line| !line.starts_with(['@', '\\']));
    let body: Vec<_> = body.collect();
    body[body.len().saturating_sub(lines)..].join("\n")
}

impl ReviewCommentAnswer {
    pub(crate) fn read(self) -> ReviewComment {
        ReviewComment {
            author: login(self.author),
            text: self.body,
            on_forge: Some(CommentOnForge {
                id: ForgeId(self.id),
                at: self.created_at.into(),
                pending: self.state == "PENDING",
            }),
        }
    }
}

impl IssueCommentAnswer {
    fn remark(self) -> Remark {
        Remark {
            id: ForgeId(self.id),
            by_bot: self.author.as_ref().is_some_and(ActorAnswer::is_bot),
            author: login(self.author),
            text: self.body,
            at: self.created_at.into(),
            verdict: None,
        }
    }
}

impl ReviewAnswer {
    /// `None` for one that isn't sent, or that only holds its threads.
    fn remark(self) -> Option<Remark> {
        let verdict = self.state.verdict()?;
        if verdict == Verdict::Commented && self.body.trim().is_empty() {
            return None;
        }
        Some(Remark {
            id: ForgeId(self.id),
            by_bot: self.author.as_ref().is_some_and(ActorAnswer::is_bot),
            author: login(self.author),
            text: self.body,
            at: self.submitted_at?.into(),
            verdict: Some(verdict),
        })
    }
}
