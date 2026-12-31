//! Whether GitHub lets someone merge a pull request with the ones under it, and what's in the way.

use std::collections::HashMap;

use model::{
    Block, Check, CheckState, ForgeRepository, Mergeable, PullRequestSummary, UnderBlock,
    merging_before,
};
use serde::Deserialize;
use serde_json::json;

use crate::{api::Api, merge::RulesAnswer, merge_queue::QueueAnswer, pull::BriefAnswer};

/// What GitHub says of one pull request, whatever is under it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum MergeStateAnswer {
    /// Also when a check that doesn't have to pass failed, which GitHub calls unstable.
    #[serde(alias = "UNSTABLE", alias = "HAS_HOOKS")]
    Clean,
    Unknown,
    /// It has conflicts.
    Dirty,
    Behind,
    #[serde(other)]
    Blocked,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum ReviewDecisionAnswer {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

/// What to read of a pull request, for a [`MergeStateAnswer`].
pub(crate) const STATE: &str = "mergeStateStatus";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InStackAnswer {
    #[serde(flatten)]
    pub brief: BriefAnswer,
    pub merge_state_status: MergeStateAnswer,
    #[serde(flatten)]
    pub rules: RulesAnswer,
    #[serde(flatten)]
    pub queue: QueueAnswer,
}

/// What GitHub says of the pull request itself.
pub(crate) struct Own<'a> {
    pub state: MergeStateAnswer,
    pub decision: Option<ReviewDecisionAnswer>,
    pub checks: &'a [Check],
}

/// Whether `pull`, which is up for review, can merge. GitHub answers for each one in its `stack` as if
/// it merged alone, so this looks at the `states` of those under it too.
pub(crate) fn mergeable(
    api: &Api,
    repository: &ForgeRepository,
    pull: &PullRequestSummary,
    own: &Own,
    stack: &[PullRequestSummary],
    states: &HashMap<usize, MergeStateAnswer>,
) -> Mergeable {
    if !stack.is_empty() && stack.iter().all(|it| it.number != pull.number) {
        // Only the first 100 of a stack are read.
        return Mergeable::Blocked(Block::LongStack);
    }
    let under: Vec<_> = merging_before(stack, pull.number).collect();
    let state_of = |number| {
        let known = states.get(&number).copied();
        known.unwrap_or(MergeStateAnswer::Unknown)
    };
    let blocked = under.iter().find_map(|under| {
        let block = UnderBlock::of(under).or(match state_of(under.number) {
            MergeStateAnswer::Clean | MergeStateAnswer::Unknown => None,
            MergeStateAnswer::Dirty => Some(UnderBlock::Conflicts),
            MergeStateAnswer::Behind | MergeStateAnswer::Blocked => Some(UnderBlock::Other),
        });
        Some(Block::Under(under.number, block?))
    });
    if let Some(block) = blocked {
        return Mergeable::Blocked(block);
    }
    if own.state == MergeStateAnswer::Dirty {
        return Mergeable::Blocked(Block::Conflicts);
    }
    let out_of_step = out_of_step(api, repository, &under, pull);
    if out_of_step == Some(true) {
        return Mergeable::Blocked(Block::OutOfStep);
    }
    let waits = |number| state_of(number) == MergeStateAnswer::Unknown;
    match own.state {
        MergeStateAnswer::Blocked => Mergeable::Blocked(own.block()),
        MergeStateAnswer::Behind => Mergeable::Blocked(Block::Behind),
        MergeStateAnswer::Unknown => Mergeable::Unknown,
        _ if out_of_step.is_none() => Mergeable::Unknown,
        _ if under.iter().any(|under| waits(under.number)) => Mergeable::Unknown,
        _ => Mergeable::Ready,
    }
}

impl Own<'_> {
    /// GitHub only says that a rule blocks it, so this looks for which.
    fn block(&self) -> Block {
        let left = self.checks.iter().filter(|check| {
            check.required && matches!(check.state, CheckState::Failed | CheckState::Running)
        });
        match (left.count(), self.decision) {
            (0, Some(ReviewDecisionAnswer::ChangesRequested)) => Block::ChangesRequested,
            (0, Some(ReviewDecisionAnswer::ReviewRequired)) => Block::NeedsApproval,
            (0, _) => Block::Rule,
            (left, _) => Block::Checks(left),
        }
    }
}

/// Whether `pull` or one `under` it is without the newest commits of the one right below. GitHub
/// refuses to merge them then, though it says of each that it can. `None` when it doesn't answer for
/// all of them.
fn out_of_step(
    api: &Api,
    repository: &ForgeRepository,
    under: &[&PullRequestSummary],
    pull: &PullRequestSummary,
) -> Option<bool> {
    #[derive(Deserialize)]
    struct RefAnswer {
        compare: Option<ComparisonAnswer>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ComparisonAnswer {
        behind_by: usize,
    }
    if under.is_empty() {
        return Some(false);
    }
    let above = under.iter().skip(1).copied().chain([pull]);
    let (mut variables, mut declared, mut asked) = (json!({}), String::new(), String::new());
    for (at, (below, above)) in under.iter().zip(above).enumerate() {
        variables[format!("below{at}")] = format!("refs/heads/{}", below.head).into();
        variables[format!("above{at}")] = above.head.as_ref().into();
        declared += &format!(", $below{at}: String!, $above{at}: String!");
        asked += &format!(
            " pair{at}: ref(qualifiedName: $below{at}) {{
                compare(headRef: $above{at}) {{ behindBy }}
            }}"
        );
    }
    let query = format!(
        "query Steps($owner: String!, $name: String!{declared}) {{
            viewer {{ login }}
            repository(owner: $owner, name: $name) {{{asked} }}
        }}"
    );
    // The rest of the page doesn't need this answer, so it does without when there's none, even once
    // GitHub takes no more requests for now.
    let about = api
        .ask_about::<HashMap<String, Option<RefAnswer>>>(repository, &query, variables)
        .ok()?;
    let pairs = about.repository.into_values();
    let behind: Vec<_> = pairs.map(|pair| Some(pair?.compare?.behind_by)).collect();
    if behind.iter().flatten().any(|&count| count > 0) {
        return Some(true);
    }
    behind.iter().all(Option::is_some).then_some(false)
}
