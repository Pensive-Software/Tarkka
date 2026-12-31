//! Where a pull request stands, in words.

use std::time::SystemTime;

use model::{
    Block, Mergeable, PullRequest, PullRequestState, PullRequestSummary, UnderBlock, merging_before,
};

use crate::age::ago;

/// More pull requests than this are counted instead of named.
const MOST_NAMED: usize = 3;

/// Such as "Merged", with what that word leaves out.
pub(super) fn stands(full: &PullRequest, now: SystemTime) -> (&'static str, Option<String>) {
    match (full.pull.state, full.mergeable) {
        (PullRequestState::Merged, _) => ("Merged", merged(full, now)),
        (PullRequestState::Closed, _) => ("Closed", Some("Not merged".into())),
        _ if full.pull.draft => ("Draft", Some("Not up for review yet".into())),
        (_, None) => ("Open", None),
        (_, Some(Mergeable::Unknown)) => (
            "Open",
            Some("GitHub hasn't said yet if it can merge".into()),
        ),
        (_, Some(Mergeable::Ready)) => ("Ready to merge", ready(full)),
        (_, Some(Mergeable::Blocked(block))) => ("Can't merge yet", Some(why_blocked(block, full))),
    }
}

fn merged(full: &PullRequest, now: SystemTime) -> Option<String> {
    let merged = full.merged.as_ref()?;
    let by = match merged.name == full.me {
        true => "you",
        false => &merged.name,
    };
    Some(format!("By {by}, {}", ago(now, merged.at)))
}

fn ready(full: &PullRequest) -> Option<String> {
    let under: Vec<_> = merging_before(&full.stack, full.pull.number).collect();
    let with_it = match under.as_slice() {
        [] => None,
        [one] => Some(format!("#{} merges with it", one.number)),
        _ => {
            let under = named(&under, |count| format!("The {count} under it"));
            Some(format!("{under} merge with it"))
        }
    };
    match (with_it, full.pull.checks.failed > 0) {
        (with_it, false) => with_it,
        (None, true) => Some("Its failed checks aren't required".into()),
        (Some(with_it), true) => Some(format!("{with_it}, and its failed checks aren't required")),
    }
}

pub(super) fn why_blocked(block: Block, full: &PullRequest) -> String {
    match block {
        Block::Under(number, UnderBlock::Closed) => format!("#{number} is closed"),
        Block::Under(number, UnderBlock::Draft) => format!("#{number} is a draft"),
        Block::Under(number, UnderBlock::Conflicts) => format!("#{number} has conflicts"),
        Block::Under(number, UnderBlock::Other) => format!("#{number} can't merge yet"),
        Block::Conflicts => format!("It conflicts with {}", full.pull.base),
        Block::OutOfStep => "Its stack has to be rebased".into(),
        Block::Checks(1) => "1 check has to pass first".into(),
        Block::Checks(count) => format!("{count} checks have to pass first"),
        Block::ChangesRequested => "Changes were asked for".into(),
        Block::NeedsApproval => "It needs an approval".into(),
        Block::Behind => format!("It's behind {}", full.target()),
        Block::Rule => format!("A rule on {} blocks it", full.target()),
        Block::NoWay => format!(
            "The rules on {} allow none of the repository's ways to merge",
            full.target()
        ),
        Block::LongStack => "Its stack is too long to know what's under it".into(),
    }
}

/// The open ones that can't merge before it does, such as "#421 and #424".
pub(super) fn above(full: &PullRequest) -> Option<String> {
    let mut stack = full.stack.iter();
    stack.find(|it| it.number == full.pull.number)?;
    let above = stack.filter(|it| it.state == PullRequestState::Open);
    let above: Vec<_> = above.collect();
    let count = |count| format!("The {count} above it in its stack");
    (!above.is_empty()).then(|| named(&above, count))
}

fn named(pulls: &[&PullRequestSummary], count: impl FnOnce(usize) -> String) -> String {
    let names: Vec<_> = pulls.iter().map(|it| format!("#{}", it.number)).collect();
    match names.as_slice() {
        [one] => one.clone(),
        [first @ .., last] if names.len() <= MOST_NAMED => {
            format!("{} and {last}", first.join(", "))
        }
        _ => count(names.len()),
    }
}

#[cfg(test)]
mod tests;
