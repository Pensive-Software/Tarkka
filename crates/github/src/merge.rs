//! Merges a pull request with the ones under it, or has the merge queue do it, and reads which ways
//! its repository lets it.
//!
//! GitHub merges in the background. Its older calls, which wait, refuse a pull request in a stack.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use model::{ForgeProblem, ForgeRepository, Merge, MergeMethod, MergePlan, WriteProblem};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    api::{Api, NoAnswer, Reply, Request, is_out_of_reach, perhaps_changed},
    pages::NodesAnswer,
    pull::{StackAnswer, StateAnswer, stack_of},
};

/// How long to wait before asking again whether it merged.
const PAUSE: Duration = Duration::from_secs(1);
/// How often to ask. Three took about 9 seconds, and GitHub says some take a few minutes.
const TRIES: usize = 180;
/// How many of those may give no answer in a row. Each can take a while when GitHub can't be reached.
const MOST_LOST: usize = 10;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum MethodAnswer {
    Merge,
    Squash,
    Rebase,
}

/// What to read of a repository, for an [`AllowedAnswer`].
pub(crate) const ALLOWED: &str =
    "viewerDefaultMergeMethod mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AllowedAnswer {
    /// The one its page offers first.
    viewer_default_merge_method: MethodAnswer,
    merge_commit_allowed: bool,
    squash_merge_allowed: bool,
    rebase_merge_allowed: bool,
}

/// What to read of a pull request, for a [`RulesAnswer`].
pub(crate) const RULES: &str = "baseRef {
    refUpdateRule { requiresLinearHistory }
    rules(first: 100) { nodes {
        type parameters { ... on PullRequestParameters { allowedMergeMethods } }
    } }
}";

/// Which ways to merge the branch it goes into forbids, by its older protection or by newer rules.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RulesAnswer {
    base_ref: Option<BaseAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BaseAnswer {
    ref_update_rule: Option<ProtectionAnswer>,
    rules: Option<NodesAnswer<RuleAnswer>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtectionAnswer {
    requires_linear_history: bool,
}

#[derive(Deserialize)]
struct RuleAnswer {
    #[serde(rename = "type")]
    kind: String,
    parameters: Option<ParametersAnswer>,
}

/// Has nothing in it for a rule about something else.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParametersAnswer {
    allowed_merge_methods: Option<Vec<MethodAnswer>>,
}

impl RulesAnswer {
    fn allowed(self) -> Vec<MethodAnswer> {
        let mut allowed = vec![
            MethodAnswer::Merge,
            MethodAnswer::Squash,
            MethodAnswer::Rebase,
        ];
        let Some(base) = self.base_ref else {
            return allowed;
        };
        let mut linear = base
            .ref_update_rule
            .is_some_and(|rule| rule.requires_linear_history);
        for rule in base.rules.into_iter().flatten() {
            linear |= rule.kind == "REQUIRED_LINEAR_HISTORY";
            let methods = rule.parameters.and_then(|it| it.allowed_merge_methods);
            if let Some(methods) = methods {
                allowed.retain(|method| methods.contains(method));
            }
        }
        allowed.retain(|method| !linear || *method != MethodAnswer::Merge);
        allowed
    }
}

/// What to read of a pull request, for a [`MessagesAnswer`].
pub(crate) const MESSAGES: &str = "
    mergeTitle: viewerMergeHeadlineText(mergeType: MERGE)
    mergeBody: viewerMergeBodyText(mergeType: MERGE)
    squashTitle: viewerMergeHeadlineText(mergeType: SQUASH)
    squashBody: viewerMergeBodyText(mergeType: SQUASH)";

/// What GitHub would write itself.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MessagesAnswer {
    merge_title: String,
    merge_body: String,
    squash_title: String,
    squash_body: String,
}

/// How a merge is going, or GitHub's reason when there's none.
#[derive(Default, Deserialize)]
#[serde(default)]
struct MergingAnswer {
    status: String,
    details: DetailsAnswer,
    message: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct DetailsAnswer {
    uuid: String,
    message: String,
    merge_method: String,
}

/// A repository and one of its pull requests, right before that merges.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BeforeAnswer {
    name_with_owner: String,
    pull_request: Option<StackedAnswer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StackedAnswer {
    #[serde(flatten)]
    pull: PullAnswer,
    stack: Option<StackAnswer<PullAnswer>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullAnswer {
    number: usize,
    state: StateAnswer,
    is_draft: bool,
    base_ref_name: String,
    is_merge_queue_enabled: bool,
}

impl From<MethodAnswer> for MergeMethod {
    fn from(method: MethodAnswer) -> Self {
        match method {
            MethodAnswer::Merge => Self::MergeCommit,
            MethodAnswer::Squash => Self::Squash,
            MethodAnswer::Rebase => Self::Rebase,
        }
    }
}

/// As [`model::PullRequest::ways`] has them. `rules` are those of the branch it all ends up on.
pub(crate) fn ways(
    allowed: &AllowedAnswer,
    rules: RulesAnswer,
    messages: MessagesAnswer,
) -> Vec<Merge> {
    let by_rules = rules.allowed();
    let way = |allowed: bool, method: MethodAnswer, title, body: String| {
        (allowed && by_rules.contains(&method)).then(|| Merge {
            method: method.into(),
            title,
            // It can be the pull request's own text, which GitHub keeps with these.
            body: body.replace("\r\n", "\n"),
        })
    };
    let ways = [
        way(
            allowed.merge_commit_allowed,
            MethodAnswer::Merge,
            messages.merge_title,
            messages.merge_body,
        ),
        way(
            allowed.squash_merge_allowed,
            MethodAnswer::Squash,
            messages.squash_title,
            messages.squash_body,
        ),
        way(
            allowed.rebase_merge_allowed,
            MethodAnswer::Rebase,
            String::new(),
            String::new(),
        ),
    ];
    let mut ways: Vec<_> = ways.into_iter().flatten().collect();
    let first = allowed.viewer_default_merge_method.into();
    ways.sort_by_key(|way| way.method != first);
    ways
}

const METHODS: [(MergeMethod, &str); 3] = [
    (MergeMethod::MergeCommit, "merge"),
    (MergeMethod::Squash, "squash"),
    (MergeMethod::Rebase, "rebase"),
];

enum Done {
    /// With the method, when GitHub says it.
    Merged(Option<MergeMethod>),
    Enqueued,
}

pub(crate) fn merge(
    api: &Api,
    repository: &ForgeRepository,
    plan: &MergePlan,
    merge: &Merge,
) -> Result<Option<MergeMethod>> {
    let method = METHODS.iter().find(|(method, _)| *method == merge.method);
    let mut input = json!({
        "merge_method": method.map(|(_, name)| name),
        "merge_action": "direct_merge",
    });
    if merge.method != MergeMethod::Rebase {
        if !merge.title.is_empty() {
            input["commit_title"] = merge.title.as_str().into();
        }
        input["commit_message"] = merge.body.as_str().into();
    }
    match ask(api, repository, plan, input)? {
        Done::Merged(method) => Ok(method),
        Done::Enqueued => bail!("GitHub put it in the merge queue instead"),
    }
}

pub(crate) fn enqueue(api: &Api, repository: &ForgeRepository, plan: &MergePlan) -> Result<()> {
    // One that merged before it was asked needs no queue.
    ask(
        api,
        repository,
        plan,
        json!({ "merge_action": "merge_queue" }),
    )
    .map(drop)
}

/// Waits until it's done.
fn ask(
    api: &Api,
    repository: &ForgeRepository,
    plan: &MergePlan,
    mut input: Value,
) -> Result<Done> {
    let before = before(api, repository, plan.number)?;
    let pull = before.pull_request.context(WriteProblem::Gone)?;
    if pull.pull.state == StateAnswer::Merged {
        return Ok(Done::Merged(None));
    }
    pull.ensure_as_in(plan)?;
    input["sha"] = plan.commit.as_str().into();
    // The older paths of a repository that was renamed only point to this one.
    let path = &before.name_with_owner;
    let path = format!("repos/{path}/pulls/{}/merge-async", plan.number);
    let asked = api.rest(Request::Put(path.clone(), input.to_string()));
    let asked = asked.map_err(|error| match error {
        NoAnswer::Refused(error) => error,
        NoAnswer::Unclear(error) => perhaps_changed(&error),
    })?;
    let mut merging = read(&asked)?;
    if merging.status.is_empty() {
        return Err(refused(api, asked.status, &merging.message)?);
    }
    // It's the same one when it was asked for before, which then goes on the way it started.
    let id = std::mem::take(&mut merging.details.uuid);
    let name = std::mem::take(&mut merging.details.merge_method);
    let known = METHODS.iter().find(|(_, known)| *known == name);
    let method = known.map(|(method, _)| *method);
    let mut lost = 0;
    for _ in 0..TRIES {
        match merging.status.as_str() {
            "merged" => return Ok(Done::Merged(method)),
            "failed" => return Err(why_not(&merging.details.message)),
            "enqueued" => return Ok(Done::Enqueued),
            "pending" => {}
            _ => break,
        }
        api.pause(PAUSE);
        let asked = api.rest(Request::Get(format!("{path}/{id}")));
        let asked = asked.map_err(anyhow::Error::from);
        match asked.and_then(|reply| read(&reply)) {
            Ok(answer) => {
                merging = answer;
                lost = 0;
            }
            // It goes on merging meanwhile.
            Err(error) => {
                lost += 1;
                if lost == MOST_LOST || is_limit(&error) {
                    return Err(perhaps_changed(&error));
                }
            }
        }
    }
    Err(WriteProblem::Unanswered.into())
}

fn is_limit(error: &anyhow::Error) -> bool {
    matches!(error.downcast_ref(), Some(ForgeProblem::RateLimited { .. }))
}

fn before(api: &Api, repository: &ForgeRepository, number: usize) -> Result<BeforeAnswer> {
    const PULL: &str = "number state isDraft baseRefName isMergeQueueEnabled";
    let query = format!(
        "query Before($owner: String!, $name: String!, $number: Int!) {{
            viewer {{ login }}
            repository(owner: $owner, name: $name) {{
                nameWithOwner
                pullRequest(number: $number) {{ {PULL} {} }}
            }}
        }}",
        stack_of(PULL),
    );
    let about = api.ask_about(repository, &query, json!({ "number": number }))?;
    Ok(about.repository)
}

impl StackedAnswer {
    /// Fails when it wouldn't merge as `plan` says. GitHub itself only looks at the commit.
    fn ensure_as_in(self, plan: &MergePlan) -> Result<()> {
        let stack: Vec<_> = (self.stack.into_iter())
            .flat_map(StackAnswer::in_order)
            .collect();
        // One that isn't in what was read of its stack has others under it that aren't known.
        let at = stack.iter().position(|pull| pull.number == plan.number);
        ensure!(
            at.is_some() || stack.is_empty(),
            WriteProblem::MergesOtherwise
        );
        let under = stack[..at.unwrap_or(0)].iter();
        let under = under.filter(|pull| pull.state != StateAnswer::Merged);
        let under: Vec<_> = under.collect();
        let lowest = under.first().copied().unwrap_or(&self.pull);
        let can_merge = |pull: &&PullAnswer| pull.state == StateAnswer::Open && !pull.is_draft;
        let numbers = under.iter().map(|pull| pull.number);
        ensure!(
            under.iter().all(can_merge)
                && numbers.eq(plan.under.iter().copied())
                && lowest.base_ref_name == plan.target.as_ref()
                && lowest.is_merge_queue_enabled == plan.queue,
            WriteProblem::MergesOtherwise
        );
        Ok(())
    }
}

fn read(reply: &Reply) -> Result<MergingAnswer> {
    serde_json::from_str(&reply.body).map_err(|error| perhaps_changed(&error.into()))
}

/// Why it stopped. GitHub only says so in words.
fn why_not(said: &str) -> anyhow::Error {
    match said {
        "Pull request head branch was modified." => WriteProblem::NewerCommits.into(),
        said => anyhow!("GitHub refused it: {said}"),
    }
}

/// Why it never started.
fn refused(api: &Api, status: u16, said: &str) -> Result<anyhow::Error> {
    Ok(match status {
        404 => WriteProblem::Gone.into(),
        403 if is_out_of_reach(said) => api.read_only()?.into(),
        _ => why_not(said),
    })
}

#[cfg(test)]
mod tests;
