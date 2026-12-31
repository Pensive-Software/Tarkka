//! Where a pull request stands, in words.

use std::time::SystemTime;

use model::{
    Block, Mergeable, PullRequest, PullRequestState, PullRequestSummary, QueuePlace, UnderBlock,
    merging_before,
};

use crate::age::{about, ago};

/// More pull requests than this are counted instead of named.
const MOST_NAMED: usize = 3;

/// Such as "Merged", with what that word leaves out.
pub(super) fn stands(full: &PullRequest, now: SystemTime) -> (&'static str, Option<String>) {
    if let Some(place) = full.queued() {
        return ("In the merge queue", in_queue(place));
    }
    let dropped = || dropped(full, now);
    match (full.pull.state, full.mergeable) {
        (PullRequestState::Merged, _) => ("Merged", merged(full, now)),
        (PullRequestState::Closed, _) => ("Closed", Some("Not merged".into())),
        _ if full.pull.draft => ("Draft", Some("Not up for review yet".into())),
        (_, None) => ("Open", dropped()),
        (_, Some(Mergeable::Unknown)) => (
            "Open",
            dropped().or_else(|| Some("GitHub hasn't said yet if it can merge".into())),
        ),
        (_, Some(Mergeable::Ready)) => ("Ready to merge", dropped().or_else(|| ready(full))),
        (_, Some(Mergeable::Blocked(block))) => ("Can't merge yet", Some(why_blocked(block, full))),
    }
}

/// Such as "1st, checks running, about 4 minutes left".
fn in_queue(place: QueuePlace) -> Option<String> {
    let parts = [
        place.position.map(ordinal),
        place.checking.then(|| "checks running".into()),
        place.left.map(|left| format!("{} left", about(left))),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn ordinal(number: usize) -> String {
    let ending = match (number % 100, number % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{number}{ending}")
}

fn dropped(full: &PullRequest, now: SystemTime) -> Option<String> {
    let dropped = full.queue.as_ref()?.dropped.as_ref()?;
    let when = format!("Dropped from the merge queue {}", ago(now, dropped.at));
    Some(match dropped.why.words() {
        Some(why) => format!("{when}. {why}"),
        None => when,
    })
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

/// The open ones above it in its stack, such as "#421 and #424".
pub(super) fn above(full: &PullRequest) -> Option<String> {
    let mut stack = full.stack.iter();
    stack.find(|it| it.number == full.pull.number)?;
    named_if_open(stack, |count| format!("The {count} above it in its stack"))
}

/// The other open ones in its stack. Drafts are among them, since they can be in the merge queue.
pub(super) fn others(full: &PullRequest) -> Option<String> {
    let others = (full.stack.iter()).filter(|it| it.number != full.pull.number);
    named_if_open(others, |count| format!("The {count} others in its stack"))
}

fn named_if_open<'a>(
    pulls: impl Iterator<Item = &'a PullRequestSummary>,
    count: impl FnOnce(usize) -> String,
) -> Option<String> {
    let open: Vec<_> = pulls
        .filter(|it| it.state == PullRequestState::Open)
        .collect();
    (!open.is_empty()).then(|| named(&open, count))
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
