//! A repository's open pull requests, as a forge lists them for one person.

use std::{
    cmp::Reverse,
    collections::HashSet,
    ffi::OsStr,
    path::{Path, PathBuf},
    time::SystemTime,
};

use gpui::SharedString;

use crate::{
    Merge, MergePlan, MergeQueue, Mergeable, MergedBy, QueuePlace, Remark, ReviewThread,
    merging_before,
};

/// What a forge calls one of its things, such as a comment. Only its backend can read it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ForgeId(pub String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestSummary {
    pub id: ForgeId,
    pub number: usize,
    /// Its page on the forge.
    pub url: String,
    pub title: SharedString,
    pub author: SharedString,
    pub state: PullRequestState,
    pub draft: bool,
    /// The branch it merges into.
    pub base: SharedString,
    /// The commit the forge has for `base`, which can be behind the branch.
    pub base_commit: String,
    /// The branch it merges, which may be in a fork.
    pub head: SharedString,
    pub head_commit: String,
    /// The ref to fetch `head_commit` by from the repository it's open in, fork or not.
    pub head_ref: String,
    pub added: usize,
    pub removed: usize,
    pub files: usize,
    /// The files it changes. The forge may leave some out when there are many.
    pub paths: ChangedPaths,
    pub labels: Vec<Label>,
    pub updated: SystemTime,
    /// When its newest commit was pushed.
    pub pushed: SystemTime,
    pub checks: Checks,
    /// Whether it conflicts with its base, as far as the forge knows yet.
    pub conflicts: bool,
    /// Each reviewer's latest review, newest first. GitHub counts replying to a comment as one too.
    pub reviews: Vec<Review>,
    /// Whether it waits for a review from the person looking.
    pub wants_you: bool,
    /// The numbers of the open ones in its stack, from the one that merges first. Empty when it isn't
    /// stacked.
    pub stack: Vec<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PullRequestState {
    #[default]
    Open,
    Merged,
    /// Without merging.
    Closed,
}

/// Something the person does to a whole pull request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateChange {
    MarkReady,
    ConvertToDraft,
    Close,
    Reopen,
    /// Everything in its stack leaves with it.
    LeaveQueue,
}

impl StateChange {
    /// Those that would change something about `pull`, whether or not the person may. `queued` is
    /// whether it's in the merge queue, which would merge a draft all the same.
    pub fn open_to(pull: &PullRequestSummary, queued: bool) -> &'static [Self] {
        match pull.state {
            PullRequestState::Open if queued && pull.draft => {
                &[Self::LeaveQueue, Self::MarkReady, Self::Close]
            }
            PullRequestState::Open if queued => &[Self::LeaveQueue, Self::Close],
            PullRequestState::Open if pull.draft => &[Self::MarkReady, Self::Close],
            PullRequestState::Open => &[Self::ConvertToDraft, Self::Close],
            PullRequestState::Merged => &[],
            PullRequestState::Closed => &[Self::Reopen],
        }
    }
}

/// The files a pull request changes, and the folders they're in by the name people know them by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChangedPaths {
    paths: Vec<PathBuf>,
    folders: Vec<SharedString>,
}

impl ChangedPaths {
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }
}

impl FromIterator<PathBuf> for ChangedPaths {
    fn from_iter<I: IntoIterator<Item = PathBuf>>(paths: I) -> Self {
        let paths: Vec<_> = paths.into_iter().collect();
        let mut folders = Vec::new();
        for folder in paths.iter().filter_map(|path| known_folder(path)) {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        Self { paths, folders }
    }
}

/// The first folder on the way to `path` that says what the file is part of, such as `kiosk` for
/// `crates/kiosk/src/till.rs`. `None` for a file outside any folder.
fn known_folder(path: &Path) -> Option<SharedString> {
    /// These only hold the folders people talk about.
    const HOLDERS: [&str; 6] = ["apps", "crates", "libs", "modules", "packages", "src"];
    let folders = || path.parent().into_iter().flat_map(Path::iter);
    let named = folders().find(|folder| !HOLDERS.iter().any(|holder| folder == holder));
    let folder = named.or(folders().last()).map(OsStr::to_string_lossy)?;
    Some(folder.into_owned().into())
}

/// A label, in the color the repository gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub name: SharedString,
    pub color: [u8; 3],
}

/// How many checks ended each way, or haven't yet. It leaves out the skipped ones, and the runs a
/// newer one replaced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    pub passed: usize,
    pub failed: usize,
    pub running: usize,
}

impl Checks {
    pub fn total(self) -> usize {
        self.passed + self.failed + self.running
    }
}

impl<'a> FromIterator<&'a Check> for Checks {
    fn from_iter<I: IntoIterator<Item = &'a Check>>(checks: I) -> Self {
        let mut counts = Self::default();
        for check in checks {
            match check.state {
                CheckState::Passed => counts.passed += 1,
                CheckState::Failed => counts.failed += 1,
                CheckState::Running => counts.running += 1,
                CheckState::Skipped => {}
            }
        }
        counts
    }
}

/// The newest run of one check on a pull request's newest commit, such as a build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub name: SharedString,
    pub state: CheckState,
    /// `None` until it starts, or when the forge doesn't say.
    pub started: Option<SystemTime>,
    /// `None` until it ends, or when the forge doesn't say.
    pub ended: Option<SystemTime>,
    /// The address of its log, or of whatever page it gives instead.
    pub log: Option<String>,
    /// Whether it has to pass before the pull request can merge.
    pub required: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Passed,
    /// Also when it needs someone to act, was cancelled, ran out of time or never finished, which
    /// GitHub calls stale.
    Failed,
    /// Started, or waiting to.
    Running,
    /// Also when it ended without saying it passed or failed, which GitHub calls neutral.
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub by: SharedString,
    pub verdict: Verdict,
    pub at: SystemTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Approved,
    ChangesRequested,
    Commented,
    /// A review that stopped counting, such as an approval from before newer commits.
    Dismissed,
}

impl PullRequestSummary {
    /// The folders its files are in, by the name people know them by.
    pub fn folders(&self) -> &[SharedString] {
        &self.paths.folders
    }

    /// Where its reviews leave it: changes one person requested outweigh another's approval.
    /// `None` until someone reviews it.
    pub fn verdict(&self) -> Option<Verdict> {
        let said = |verdict| self.reviews.iter().any(|review| review.verdict == verdict);
        [Verdict::ChangesRequested, Verdict::Approved]
            .into_iter()
            .find(|&verdict| said(verdict))
            .or(self.reviews.first().map(|review| review.verdict))
    }

    /// Whether commits were pushed after its newest review.
    pub fn pushed_since_review(&self) -> bool {
        (self.reviews.first()).is_some_and(|newest| self.pushed > newest.at)
    }

    /// Whether it's open and no draft.
    pub fn is_up_for_review(&self) -> bool {
        self.state == PullRequestState::Open && !self.draft
    }

    pub(crate) fn change(&mut self, change: StateChange) {
        match change {
            StateChange::MarkReady => self.draft = false,
            StateChange::ConvertToDraft => self.draft = true,
            StateChange::Close => self.state = PullRequestState::Closed,
            StateChange::Reopen => self.state = PullRequestState::Open,
            StateChange::LeaveQueue => {}
        }
    }

    /// Lines added and removed.
    pub fn lines(&self) -> usize {
        self.added + self.removed
    }
}

/// One pull request with everything said about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub pull: PullRequestSummary,
    /// The name the person looking goes by on the forge.
    pub me: SharedString,
    /// Markdown, and empty when its author wrote none.
    pub description: String,
    pub checks: Vec<Check>,
    /// Oldest first. If there are very many, the oldest ones may be missing.
    pub commits: Vec<CommitOnForge>,
    /// The people and teams asked for a review who haven't given one since.
    pub waiting_on: Vec<SharedString>,
    pub threads: Vec<ReviewThread>,
    /// What was said about it as a whole, oldest first.
    pub remarks: Vec<Remark>,
    /// Its stack from the one that merges first, with itself and those that merged or were closed.
    /// They're without their checks, reviews, labels and paths. Empty when it isn't stacked.
    pub stack: Vec<PullRequestSummary>,
    /// What the person may do to it as it is now.
    pub can: Vec<StateChange>,
    /// `None` when it isn't up for review, it's in the merge queue, or the person may not merge it.
    pub mergeable: Option<Mergeable>,
    /// `None` when it merges without one.
    pub queue: Option<MergeQueue>,
    /// Each way its repository lets it merge, with the message its forge would write. The one the forge
    /// offers first comes first.
    pub ways: Vec<Merge>,
    /// `None` until it merges.
    pub merged: Option<MergedBy>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitOnForge {
    pub sha: String,
    pub author: SharedString,
}

/// The commits that were pushed to a pull request since someone read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCommits {
    /// `None` when the commit they read is no longer in the pull request, such as after a force push.
    /// Then there's nothing to count from.
    pub count: Option<usize>,
    /// Who wrote them. `None` when that's more than one person, or the person looking.
    pub by: Option<SharedString>,
}

impl PullRequest {
    /// Has it as it is after `change`, in its stack too.
    pub fn change(&mut self, change: StateChange) {
        let number = self.pull.number;
        let in_stack = self.stack.iter_mut().filter(|it| it.number == number);
        for pull in in_stack.chain([&mut self.pull]) {
            pull.change(change);
        }
        if let (StateChange::Close | StateChange::LeaveQueue, Some(queue)) =
            (change, &mut self.queue)
        {
            queue.place = None;
        }
        let may_leave = self.can.contains(&StateChange::LeaveQueue);
        self.follow_state();
        if !may_leave {
            self.can.retain(|&can| can != StateChange::LeaveQueue);
        }
    }

    /// Has what may be done to it follow from its state and its place in the queue.
    pub(crate) fn follow_state(&mut self) {
        let queued = self.queued().is_some();
        self.can = StateChange::open_to(&self.pull, queued).to_vec();
        self.mergeable = (self.pull.is_up_for_review() && !queued).then_some(Mergeable::Unknown);
    }

    /// The branch its commits end up on. In a stack that's the base of the lowest one that hasn't
    /// merged, whose rules are the ones that count.
    pub fn target(&self) -> &SharedString {
        let mut under = merging_before(&self.stack, self.pull.number);
        &under.next().unwrap_or(&self.pull).base
    }

    /// How it merges, for someone who saw `commit` as its newest.
    pub fn merge_plan(&self, commit: String) -> MergePlan {
        let number = self.pull.number;
        MergePlan {
            number,
            commit,
            target: self.target().clone(),
            under: merging_before(&self.stack, number)
                .map(|pull| pull.number)
                .collect(),
            queue: self.queue.is_some(),
        }
    }

    pub fn queued(&self) -> Option<QueuePlace> {
        self.queue.as_ref()?.place
    }

    /// Has it as it is once the person added it to the merge queue.
    pub(crate) fn enqueue(&mut self) {
        let queue = self.queue.get_or_insert_default();
        queue.place = Some(QueuePlace {
            mine: true,
            ..QueuePlace::default()
        });
        self.follow_state();
    }

    /// Has it as it is once the person merged it, with everything under it.
    pub(crate) fn merge(&mut self, at: SystemTime) {
        let number = self.pull.number;
        let last = self.stack.iter().position(|pull| pull.number == number);
        let under = &mut self.stack[..last.map_or(0, |last| last + 1)];
        for pull in under.iter_mut().chain([&mut self.pull]) {
            pull.state = PullRequestState::Merged;
        }
        self.can.clear();
        self.mergeable = None;
        self.merged = Some(MergedBy {
            name: self.me.clone(),
            at,
        });
    }

    /// The commits that were pushed after `commit`, or `None` when that's still the newest.
    pub fn since(&self, commit: &str) -> Option<NewCommits> {
        if self.pull.head_commit == commit {
            return None;
        }
        let read = self.commits.iter().rposition(|it| it.sha == commit);
        let new = read.map(|read| &self.commits[read + 1..]);
        let by = new.and_then(|new| new.first()).map(|first| &first.author);
        let by = by.filter(|by| **by != self.me);
        let alone = |by: &&SharedString| new.into_iter().flatten().all(|it| it.author == **by);
        Some(NewCommits {
            count: new.map(<[_]>::len),
            by: by.filter(alone).cloned(),
        })
    }
}

/// Some of the open pull requests, since reading all of them can take a minute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestPart {
    /// The name the person looking goes by on the forge.
    pub me: SharedString,
    /// The one updated last comes first, here and from one part to the next.
    pub pulls: Vec<PullRequestSummary>,
    /// How many are open, counting those in the other parts.
    pub total: usize,
    /// `None` when this is the last.
    pub next: Option<NextPart>,
}

/// Where the next part starts. Only the backend that gave it can read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextPart(pub String);

/// The open pull requests, and what the person looking has to do with them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PullRequests {
    /// The name they go by on the forge.
    pub me: SharedString,
    /// The one updated last comes first.
    pub open: Vec<PullRequestSummary>,
    /// The numbers of the ones with commits pushed since they last read them.
    pub unread: HashSet<usize>,
}

impl PullRequests {
    /// Takes in `part`, in place of what was read before of the ones it has. One updated while the
    /// parts are read moves out of those still to come, so add the first part again after the last.
    pub fn add(&mut self, part: PullRequestPart) {
        let added: HashSet<_> = part.pulls.iter().map(|pull| pull.number).collect();
        self.me = part.me;
        self.open.retain(|pull| !added.contains(&pull.number));
        self.open.extend(part.pulls);
        self.open.sort_by_key(|pull| Reverse(pull.updated));
    }

    /// Drops the ones not numbered in `numbers`, such as those closed since.
    pub(crate) fn keep(&mut self, numbers: &HashSet<usize>) {
        self.open.retain(|pull| numbers.contains(&pull.number));
    }

    /// Other people's that change one of `files` too, such as those their branch changes, with the
    /// first such file. The one with the most in common comes first.
    pub fn nearby(&self, files: &HashSet<PathBuf>) -> Vec<(&PullRequestSummary, &Path)> {
        let others = self.open.iter().filter(|pull| pull.author != self.me);
        let mut nearby: Vec<_> = others
            .filter_map(|pull| {
                let paths = pull.paths.paths().iter();
                let mut shared = paths.filter(|path| files.contains(*path));
                let first = shared.next()?;
                Some((shared.count(), pull, first.as_path()))
            })
            .collect();
        nearby.sort_by_key(|&(more, ..)| Reverse(more));
        (nearby.into_iter())
            .map(|(_, pull, path)| (pull, path))
            .collect()
    }

    pub fn get(&self, number: usize) -> Option<&PullRequestSummary> {
        self.open.iter().find(|pull| pull.number == number)
    }

    /// The ones waiting for their review.
    pub fn wanted(&self) -> impl Iterator<Item = &PullRequestSummary> {
        self.open.iter().filter(|pull| pull.wants_you)
    }

    /// The stack `number` is in, from the one that merges first.
    pub fn stack(&self, number: usize) -> Option<&[usize]> {
        let stack = &self.get(number)?.stack;
        (stack.len() > 1).then_some(stack)
    }
}

#[cfg(test)]
mod tests;
