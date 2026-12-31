//! Writes on a pull request: comments, replies, and the review they're sent with. Also makes it a
//! draft, closes it, or takes that back, and takes it out of the merge queue.
//!
//! GitHub keeps comments that aren't sent in a pending review, one for each person and pull request.
//! It starts one by itself for the first comment, and drops it with the last unless it has a summary.

use anyhow::{Context as _, Result, bail, ensure};
use model::{
    DiffLine, ForgeId, NewComment, NewReview, ReviewComment, ReviewThread, StateChange, Verdict,
    WriteProblem,
};
use serde::{Deserialize, de::IgnoredAny};
use serde_json::{Value, json};

use crate::{
    api::{Api, perhaps_changed},
    full::{ReviewCommentAnswer, ReviewThreadAnswer, comment_fields, thread_fields},
    pages::NodesAnswer,
    pull::{StackAnswer, stack_of},
};

/// GitHub's documentation doesn't say, so this is what it took when tried. Its diffs show as many
/// lines around a change.
pub(crate) const COMMENT_REACH: usize = 3;

/// What `addPullRequestReviewThread` gives.
#[derive(Deserialize)]
struct AddedThreadAnswer {
    /// `None` for a line out of [`COMMENT_REACH`], or a file the pull request doesn't change. GitHub
    /// gives no error for either.
    thread: Option<NewThreadAnswer>,
}

#[derive(Deserialize)]
struct NewThreadAnswer {
    #[serde(flatten)]
    thread: ReviewThreadAnswer,
    first: NodesAnswer<WrittenOnAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WrittenOnAnswer {
    id: String,
    /// The one GitHub took the lines to be of.
    original_commit: Option<GitCommitAnswer>,
}

#[derive(Deserialize)]
struct GitCommitAnswer {
    oid: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditedCommentAnswer {
    pull_request_review_comment: Option<ReviewCommentAnswer>,
}

#[derive(Deserialize)]
struct ReplyAnswer {
    comment: Option<ReviewCommentAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartedReviewAnswer {
    pull_request_review: Option<ReviewIdAnswer>,
}

#[derive(Deserialize)]
struct ReviewIdAnswer {
    id: String,
}

#[derive(Deserialize)]
struct PendingReviewAnswer {
    id: String,
    body: String,
    comments: CountAnswer,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CountAnswer {
    total_count: usize,
}

pub(crate) fn save_comment(
    api: &Api,
    pull: &ForgeId,
    commit: &str,
    comment: &NewComment,
) -> Result<ReviewThread> {
    let mut input = json!({
        "pullRequestId": pull.0,
        "path": comment.path.to_string_lossy(),
        "body": comment.text,
        "subjectType": "FILE",
    });
    if let Some((first, last)) = comment.lines {
        let (side, line) = side(last);
        input["subjectType"] = "LINE".into();
        input["line"] = line.into();
        input["side"] = side.into();
        if first != last {
            let (side, line) = self::side(first);
            input["startLine"] = line.into();
            input["startSide"] = side.into();
        }
    }
    let read = format!(
        "thread {{ {} first: comments(first: 1) {{ nodes {{ id originalCommit {{ oid }} }} }} }}",
        thread_fields()
    );
    let added: AddedThreadAnswer = api.change("addPullRequestReviewThread", input, &read)?;
    let Some(NewThreadAnswer { thread, first }) = added.thread else {
        drop_empty_review(api, pull).ok();
        return Err(WriteProblem::NoPlace.into());
    };
    // GitHub takes the lines to be the newest commit's, and can't be told which they're of.
    let first = first.into_iter().next();
    let elsewhere = first.filter(|comment| {
        let written_on = comment.original_commit.as_ref();
        written_on.is_some_and(|written_on| written_on.oid != commit)
    });
    if let Some(misplaced) = elsewhere.filter(|_| comment.lines.is_some()) {
        delete_comment(api, &ForgeId(misplaced.id)).map_err(|error| perhaps_changed(&error))?;
        return Err(WriteProblem::NewerCommits.into());
    }
    thread.read(api)
}

/// The side of the diff that `line` is on, and its number there.
fn side(line: DiffLine) -> (&'static str, usize) {
    match line {
        DiffLine::Old(line) => ("LEFT", line + 1),
        DiffLine::New(line) => ("RIGHT", line + 1),
    }
}

pub(crate) fn edit_comment(api: &Api, comment: &ForgeId, text: &str) -> Result<ReviewComment> {
    let edited: EditedCommentAnswer = api.change(
        "updatePullRequestReviewComment",
        json!({ "pullRequestReviewCommentId": comment.0, "body": text }),
        &format!("pullRequestReviewComment {{ {} }}", comment_fields()),
    )?;
    let edited = edited.pull_request_review_comment;
    Ok(edited.context(WriteProblem::Unanswered)?.read())
}

pub(crate) fn delete_comment(api: &Api, comment: &ForgeId) -> Result<()> {
    let input = json!({ "id": comment.0 });
    match change(api, "deletePullRequestReviewComment", input) {
        Err(error) if error.downcast_ref() == Some(&WriteProblem::Gone) => Ok(()),
        deleted => deleted,
    }
}

pub(crate) fn reply(
    api: &Api,
    pull: &ForgeId,
    thread: &ForgeId,
    text: &str,
    in_review: bool,
) -> Result<ReviewComment> {
    let mut input = json!({ "pullRequestReviewThreadId": thread.0, "body": text });
    let mut started = false;
    if in_review {
        // The review may have been sent from GitHub's own page since the person last saw it, and
        // then the reply would go out at once.
        input["pullRequestReviewId"] = match pending_review(api, pull)? {
            Some(review) => review.id,
            None => {
                started = true;
                start_review(api, pull)?
            }
        }
        .into();
    }
    let read = format!("comment {{ {} }}", comment_fields());
    let reply = api.change("addPullRequestReviewThreadReply", input, &read);
    let reply = reply.and_then(|reply: ReplyAnswer| {
        let reply = reply.comment;
        reply.context("GitHub didn't take the reply")
    });
    if let Err(error) = &reply
        && started
        && error.downcast_ref() != Some(&WriteProblem::Unanswered)
    {
        drop_empty_review(api, pull).ok();
    }
    Ok(reply?.read())
}

pub(crate) fn set_resolved(api: &Api, thread: &ForgeId, resolved: bool) -> Result<()> {
    let mutation = match resolved {
        true => "resolveReviewThread",
        false => "unresolveReviewThread",
    };
    change(api, mutation, json!({ "threadId": thread.0 }))
}

pub(crate) fn send_review(
    api: &Api,
    pull: &ForgeId,
    commit: &str,
    review: &NewReview,
) -> Result<()> {
    let event = match review.verdict {
        Verdict::Approved => "APPROVE",
        Verdict::ChangesRequested => "REQUEST_CHANGES",
        Verdict::Commented => "COMMENT",
        Verdict::Dismissed => bail!("a review can't be sent dismissed"),
    };
    let mut input = json!({ "event": event, "body": review.text });
    match pending_review(api, pull)? {
        Some(pending) => {
            input["pullRequestReviewId"] = pending.id.into();
            change(api, "submitPullRequestReview", input)
        }
        None => {
            input["pullRequestId"] = pull.0.as_str().into();
            input["commitOID"] = commit.into();
            change(api, "addPullRequestReview", input)
        }
    }
}

pub(crate) fn change_state(api: &Api, pull: &ForgeId, to: StateChange) -> Result<()> {
    let (mutation, id) = match to {
        StateChange::LeaveQueue => return leave_queue(api, pull),
        StateChange::MarkReady => ("markPullRequestReadyForReview", "pullRequestId"),
        StateChange::ConvertToDraft => ("convertPullRequestToDraft", "pullRequestId"),
        StateChange::Close => ("closePullRequest", "pullRequestId"),
        StateChange::Reopen => ("reopenPullRequest", "pullRequestId"),
    };
    change(api, mutation, json!({ id: pull.0 }))
}

/// GitHub only takes the lowest one of a stack out of the queue, and all those above it with it. For
/// another one it says that the branch it's based on has no queue.
fn leave_queue(api: &Api, pull: &ForgeId) -> Result<()> {
    #[derive(Deserialize)]
    struct PullAnswer {
        /// `None` once it was deleted.
        node: Option<InStackAnswer>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct InStackAnswer {
        merge_queue_entry: Option<IgnoredAny>,
        stack: Option<StackAnswer<QueuedAnswer>>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct QueuedAnswer {
        id: String,
        merge_queue_entry: Option<IgnoredAny>,
    }
    const ENTRY: &str = "mergeQueueEntry { id }";
    let stack = stack_of(&format!("id {ENTRY}"));
    let query = format!(
        "query Queued($id: ID!) {{ node(id: $id) {{ ... on PullRequest {{ {ENTRY} {stack} }} }} }}"
    );
    let answer: PullAnswer = api.ask(&query, json!({ "id": pull.0 }))?;
    let own = answer.node.context(WriteProblem::Gone)?;
    let mut stack = own.stack.into_iter().flat_map(StackAnswer::in_order);
    let lowest = stack.find(|it| it.merge_queue_entry.is_some());
    // One that was just added may not show it yet, so when none does, GitHub decides.
    ensure!(
        own.merge_queue_entry.is_some() || lowest.is_none(),
        "it isn't in the merge queue, though others in its stack are"
    );
    let lowest = lowest.map_or(pull.0.clone(), |it| it.id);
    change(api, "dequeuePullRequest", json!({ "id": lowest }))
}

fn start_review(api: &Api, pull: &ForgeId) -> Result<String> {
    let input = json!({ "pullRequestId": pull.0 });
    let started: StartedReviewAnswer =
        api.change("addPullRequestReview", input, "pullRequestReview { id }")?;
    let review = started.pull_request_review;
    Ok(review.context(WriteProblem::Unanswered)?.id)
}

/// Deletes the pending review if nothing is in it, after GitHub refused what it was started for.
/// Otherwise the next reply that should go out at once would wait in it.
fn drop_empty_review(api: &Api, pull: &ForgeId) -> Result<()> {
    let empty = pending_review(api, pull)?
        .filter(|review| review.comments.total_count == 0 && review.body.is_empty());
    let Some(review) = empty else {
        return Ok(());
    };
    let input = json!({ "pullRequestReviewId": review.id });
    change(api, "deletePullRequestReview", input)
}

/// The review of `pull` that the person hasn't sent. GitHub shows nobody else's.
fn pending_review(api: &Api, pull: &ForgeId) -> Result<Option<PendingReviewAnswer>> {
    #[derive(Deserialize)]
    struct PullAnswer {
        /// `None` once it was deleted.
        node: Option<ReviewsAnswer>,
    }
    #[derive(Deserialize)]
    struct ReviewsAnswer {
        reviews: Option<NodesAnswer<PendingReviewAnswer>>,
    }
    let query = "query Pending($id: ID!) { node(id: $id) { ... on PullRequest {
        reviews(states: PENDING, first: 1) { nodes { id body comments { totalCount } } }
    } } }";
    let answer: PullAnswer = api.ask(query, json!({ "id": pull.0 }))?;
    let reviews = answer.node.context(WriteProblem::Gone)?.reviews;
    Ok(reviews.into_iter().flatten().next())
}

/// Runs a mutation whose answer says nothing the caller doesn't know.
fn change(api: &Api, mutation: &str, input: Value) -> Result<()> {
    let _: IgnoredAny = api.change(mutation, input, "clientMutationId")?;
    Ok(())
}
