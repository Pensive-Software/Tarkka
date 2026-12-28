//! One pull request on its forge: reading it, and the person's review, which it keeps saving there
//! whether a page shows it or not.

use std::{
    collections::{HashMap, HashSet},
    mem,
    rc::Rc,
    time::{Duration, SystemTime},
};

use anyhow::Result;
use futures::channel::oneshot;
use gpui::{App, Context, Task};

pub use self::{
    pending::{NotSaved, PendingComment, PendingId},
    replying::{DraftReply, EarlierTextArrived},
    sending::{DraftReview, ReviewSent},
};
use self::{
    pending::{Step, There},
    resolving::Resolving,
    waiting::waiting_replies_in,
};
use crate::{
    Backend, CommentsOn, Failure, ForgeBackend, ForgeId, ForgeProblem, ForgeRepository, NewComment,
    PullRequest, PullRequestSummary, ReviewThread, UnsentComment, UnsentPage, WriteProblem, clock,
    queue::Queue,
};

mod pending;
mod replying;
mod resolving;
mod sending;
mod waiting;

/// The least time between two reads by [`LivePullRequest::catch_up`].
const CATCH_UP_AFTER: Duration = Duration::from_secs(60);
/// How long until a comment is tried again by itself once the forge couldn't be reached.
pub const SAVE_AGAIN_AFTER: Duration = Duration::from_secs(30);

/// How much is known of a pull request.
#[derive(Clone)]
pub enum KnownPullRequest {
    /// What its list has.
    Listed(Box<PullRequestSummary>),
    /// Everything but the comments that aren't sent. One that says the same when it's read again
    /// stays the same `Rc`.
    Read(Rc<PullRequest>),
}

impl KnownPullRequest {
    pub fn pull(&self) -> &PullRequestSummary {
        match self {
            Self::Listed(pull) => pull,
            Self::Read(full) => &full.pull,
        }
    }

    pub fn full(&self) -> Option<&Rc<PullRequest>> {
        match self {
            Self::Listed(_) => None,
            Self::Read(full) => Some(full),
        }
    }
}

/// Every failure is held for the badge without a toast, so show it.
pub struct LivePullRequest {
    backend: Backend<dyn ForgeBackend>,
    repository: ForgeRepository,
    known: KnownPullRequest,
    /// The calls take turns, so a read has everything that was written before it.
    queue: Queue,
    /// In the order they were written or read.
    pending: Vec<PendingComment>,
    next: usize,
    review: DraftReview,
    resolving: Vec<Resolving>,
    /// The replies the person is writing or sending, at most one for each thread.
    replies: Vec<DraftReply>,
    /// When [`Self::catch_up`] last read the pull request.
    caught_up_at: Option<SystemTime>,
}

enum Answer {
    /// What the forge has of the comment now.
    Has(Option<There>),
    Read(Box<PullRequest>),
}

impl LivePullRequest {
    /// `pull` is what's known of it until it's read.
    pub(crate) fn new(
        backend: Backend<dyn ForgeBackend>,
        repository: ForgeRepository,
        pull: PullRequestSummary,
    ) -> Self {
        Self {
            backend,
            repository,
            known: KnownPullRequest::Listed(pull.into()),
            queue: Queue::default(),
            pending: Vec::new(),
            next: 0,
            review: DraftReview::default(),
            resolving: Vec::new(),
            replies: Vec::new(),
            caught_up_at: None,
        }
    }

    pub fn repository(&self) -> &ForgeRepository {
        &self.repository
    }

    pub(crate) fn is(&self, repository: &ForgeRepository, number: usize) -> bool {
        self.repository == *repository && self.known.pull().number == number
    }

    /// As it was read last.
    pub fn known(&self) -> &KnownPullRequest {
        &self.known
    }

    /// Its newest commit when it was read last.
    pub fn head(&self) -> &str {
        &self.known.pull().head_commit
    }

    /// As [`ForgeBackend::comment_reach`] says.
    pub fn comment_reach(&self) -> usize {
        self.backend.known(ForgeBackend::comment_reach)
    }

    /// The comments and replies in the person's unsent review, without those that are being deleted.
    fn in_review(&self) -> impl Iterator<Item = &PendingComment> {
        self.pending.iter().filter(|comment| !comment.deleted)
    }

    /// The comments in the person's unsent review that aren't [replies](Self::waiting_replies).
    pub fn pending(&self) -> impl Iterator<Item = &PendingComment> {
        self.in_review()
            .filter(|comment| comment.unsent.answers.is_none())
    }

    /// How many comments and replies are in the person's unsent review.
    pub fn waiting(&self) -> usize {
        self.in_review().count()
    }

    pub fn comments_on(&self) -> CommentsOn {
        CommentsOn::PullRequest {
            repository: self.repository.clone(),
            number: self.known.pull().number,
        }
    }

    /// What would be lost with the app, without the comments that are `being_changed`.
    pub fn unsaved(&self, being_changed: Vec<PendingId>) -> UnsentPage {
        let unsaved = self.in_review().filter(|comment| !comment.is_saved());
        let unsaved = unsaved.filter(|comment| !being_changed.contains(&comment.id));
        let edited = |id| (self.edit_of(id)).is_some_and(|reply| reply.has_changes());
        let unsaved = unsaved.filter(|comment| !edited(comment.id));
        let me = self.known.full().map(|full| &*full.me).unwrap_or_default();
        let replies = self.replies.iter().filter_map(|reply| reply.unsent(me));
        UnsentPage {
            on: self.comments_on(),
            title: self.known.pull().title.to_string(),
            summary: self.review.unsent(),
            comments: unsaved
                .map(|comment| comment.unsent.clone())
                .chain(replies)
                .collect(),
        }
    }

    /// Reads everything about it into [`Self::known`], and the comments that aren't sent into
    /// [`Self::pending`].
    pub fn read(&mut self, cx: &mut Context<Self>) -> Task<Result<()>> {
        let (answer, answered) = oneshot::channel();
        self.queue.push(
            async move |this, cx| {
                let Ok(reading) = this.update(cx, |this, cx| this.call_read(cx)) else {
                    return;
                };
                let read = reading.await;
                let read = this.update(cx, |this, cx| {
                    this.take(read?, cx);
                    let failed = |comment: &PendingComment| {
                        (comment.failed.as_ref()).is_some_and(|failed| !failed.deleting)
                    };
                    this.run_all(failed, cx);
                    Ok(())
                });
                if let Ok(read) = read {
                    answer.send(read).ok();
                }
            },
            cx,
        );
        cx.spawn(async move |_, _| answered.await?)
    }

    /// Call it when someone comes back to the pull request. Reads it again, unless this did so less
    /// than a minute ago. If GitHub can't be reached, everything read before stays.
    pub fn catch_up(&mut self, now: SystemTime, cx: &mut Context<Self>) {
        let age = (self.caught_up_at).map(|was| now.duration_since(was).unwrap_or_default());
        if age.is_none_or(|age| age >= CATCH_UP_AFTER) {
            self.caught_up_at = Some(now);
            self.read(cx).detach();
        }
    }

    /// GitHub just refused a comment because the pull request has newer commits. This reads the pull
    /// request, so that the person can be told. Unlike [`Self::read`], it doesn't try to save the
    /// comments that failed, since GitHub would refuse them again.
    fn read_newer_commits(&mut self, cx: &mut Context<Self>) {
        self.queue.push(
            async move |this, cx| {
                let Ok(reading) = this.update(cx, |this, cx| this.call_read(cx)) else {
                    return;
                };
                if let Ok(full) = reading.await {
                    this.update(cx, |this, cx| this.take(full, cx)).ok();
                }
            },
            cx,
        );
    }

    /// Has `unsent` as the comment `id`, or as a new one when that's gone. Its lines are those of
    /// `commit`, unless it hasn't `moved` since it was last here.
    pub fn put(
        &mut self,
        id: Option<PendingId>,
        mut unsent: UnsentComment,
        commit: String,
        moved: bool,
        cx: &mut Context<Self>,
    ) -> PendingId {
        let known = id.and_then(|id| self.find(id));
        let id = match known {
            Some(comment) => {
                if moved {
                    comment.commit = commit;
                } else {
                    unsent.thread.place = comment.unsent.thread.place.clone();
                }
                comment.unsent = unsent;
                comment.deleted = false;
                comment.id
            }
            None => self.add(unsent, commit, None),
        };
        self.show_own_replies();
        self.try_again(id, cx);
        id
    }

    pub fn delete(&mut self, id: PendingId, cx: &mut Context<Self>) {
        if let Some(comment) = self.find(id) {
            comment.deleted = true;
        }
        self.show_own_replies();
        self.try_again(id, cx);
    }

    /// Tries to save a comment that couldn't be.
    pub fn try_again(&mut self, id: PendingId, cx: &mut Context<Self>) {
        if let Some(comment) = self.find(id) {
            comment.failed = None;
        }
        self.run(id, cx);
        cx.notify();
    }

    /// Notes which comments are ticked.
    pub fn mark(
        &mut self,
        marks: impl IntoIterator<Item = (PendingId, bool)>,
        cx: &mut Context<Self>,
    ) {
        for (id, included) in marks {
            if let Some(comment) = self.find(id) {
                comment.unsent.included = included;
            }
        }
        cx.notify();
    }

    fn known_thread(&mut self, id: &ForgeId) -> Option<&mut ReviewThread> {
        match &mut self.known {
            KnownPullRequest::Read(full) => thread_of(Rc::make_mut(full), id),
            KnownPullRequest::Listed(_) => None,
        }
    }

    fn find(&mut self, id: PendingId) -> Option<&mut PendingComment> {
        self.pending.iter_mut().find(|comment| comment.id == id)
    }

    fn add(&mut self, unsent: UnsentComment, commit: String, there: Option<There>) -> PendingId {
        let id = PendingId(self.next);
        self.next += 1;
        self.pending.push(PendingComment {
            id,
            unsent,
            commit,
            there,
            maybe: None,
            deleted: false,
            running: false,
            failed: None,
        });
        id
    }

    fn run_all(&mut self, which: impl Fn(&PendingComment) -> bool, cx: &mut Context<Self>) {
        let which = self.pending.iter().filter(|comment| which(comment));
        for id in which.map(|comment| comment.id).collect::<Vec<_>>() {
            self.run(id, cx);
        }
    }

    /// Calls the forge until it has the comment as it is here by then, or a call fails.
    fn run(&mut self, id: PendingId, cx: &mut Context<Self>) {
        let Some(comment) = self.find(id).filter(|comment| !comment.running) else {
            return;
        };
        comment.running = true;
        self.queue.push(
            async move |this, cx| {
                while let Ok(Some((sent, call))) = this.update(cx, |this, cx| this.next(id, cx)) {
                    let answer = call.await;
                    this.update(cx, |this, cx| this.answered(id, sent, answer, cx))
                        .ok();
                }
            },
            cx,
        );
    }

    /// `None` once there's nothing left to do. Gives how the comment is now too, since it can
    /// change before there's an answer.
    fn next(
        &mut self,
        id: PendingId,
        cx: &mut Context<Self>,
    ) -> Option<(NewComment, Task<Result<Answer>>)> {
        let comment = self.find(id).filter(|comment| comment.running)?;
        let sent = comment.here();
        if comment.maybe.is_some() {
            let read = self.call_read(cx);
            let read = cx.spawn(async move |_, _| Ok(Answer::Read(Box::new(read.await?))));
            return Some((sent, read));
        }
        let (step, commit) = (comment.step(), comment.commit.clone());
        let answers = comment.unsent.answers.clone();
        let Some(step) = step else {
            self.settle(id, cx);
            return None;
        };
        const FAILED: &str = "Couldn't save your comment";
        let call = match step {
            Step::Impossible => Task::ready(Err(WriteProblem::NoPlace.into())),
            Step::Save | Step::Move(_) if sent.lines.is_some() && commit != self.head() => {
                Task::ready(Err(WriteProblem::NewerCommits.into()))
            }
            Step::Save if let Some(thread) = answers => {
                let (pull, NewComment { path, text, .. }) =
                    (self.known.pull().id.clone(), sent.clone());
                self.call(
                    FAILED,
                    move |forge| {
                        let reply = forge.reply(&pull, &thread, &text, true)?;
                        Ok(Answer::Has(There::of_reply(&path, &reply)))
                    },
                    cx,
                )
            }
            Step::Save => {
                let (pull, new) = (self.known.pull().id.clone(), sent.clone());
                self.call(
                    FAILED,
                    move |forge| {
                        let there = There::of(&forge.save_comment(&pull, &commit, &new)?);
                        Ok(Answer::Has(there.map(|it| There { said: new, ..it })))
                    },
                    cx,
                )
            }
            Step::Edit(there) => self.call(
                FAILED,
                move |forge| {
                    forge.edit_comment(&there.id, &there.said.text)?;
                    Ok(Answer::Has(Some(there)))
                },
                cx,
            ),
            Step::Move(there) | Step::Delete(there) => self.call(
                "Couldn't delete your comment",
                move |forge| {
                    forge.delete_comment(&there)?;
                    Ok(Answer::Has(None))
                },
                cx,
            ),
        };
        Some((sent, call))
    }

    fn answered(
        &mut self,
        id: PendingId,
        sent: NewComment,
        answer: Result<Answer>,
        cx: &mut Context<Self>,
    ) {
        match answer {
            Ok(Answer::Has(there)) => {
                if let Some(comment) = self.find(id) {
                    comment.there = there;
                }
            }
            Ok(Answer::Read(full)) => self.take(*full, cx),
            Err(error) => self.fail(id, sent, error, cx),
        }
    }

    fn fail(
        &mut self,
        id: PendingId,
        sent: NewComment,
        error: anyhow::Error,
        cx: &mut Context<Self>,
    ) {
        let Some(comment) = self.find(id) else {
            return;
        };
        match error.downcast_ref() {
            // It was deleted on the forge, so it's saved as a new one.
            Some(WriteProblem::Gone) if comment.there.take().is_some() => return,
            Some(WriteProblem::Unanswered) => {
                comment.maybe.get_or_insert(sent);
            }
            _ => {}
        }
        // Deleting it was undone meanwhile, or it was deleted before it was ever saved.
        if comment.is_saved() {
            return;
        }
        let refused_commit = matches!(error.downcast_ref(), Some(WriteProblem::NewerCommits))
            .then(|| comment.commit.clone());
        let deleting = mem::take(&mut comment.deleted);
        // Deleting something later, once it's back on the page, would come as a surprise.
        let wait = again_after(&error).filter(|_| !deleting);
        let again = wait.map(|wait| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| this.run(id, cx)).ok();
            })
        });
        comment.running = false;
        comment.failed = Some(NotSaved {
            error,
            deleting,
            unsure: comment.maybe.is_some(),
            again,
        });
        self.show_own_replies();
        if refused_commit.is_some_and(|commit| commit == self.head()) {
            self.read_newer_commits(cx);
        }
        cx.notify();
    }

    /// The forge has the comment as it is here, or no longer has one that was deleted.
    fn settle(&mut self, id: PendingId, cx: &mut Context<Self>) {
        if let Some(comment) = self.find(id) {
            comment.running = false;
            comment.failed = None;
        }
        (self.pending).retain(|comment| comment.id != id || !comment.deleted);
        self.show_own_replies();
        cx.notify();
        // The forge can be reached.
        let waits = |comment: &PendingComment| {
            (comment.failed.as_ref()).is_some_and(|failed| failed.again.is_some())
        };
        self.run_all(waits, cx);
    }

    /// The comments and replies that aren't sent go apart from the rest of `full`. The forge's word
    /// goes for each one that has nothing left to save.
    fn take(&mut self, mut full: PullRequest, cx: &mut Context<Self>) {
        self.find_review(&full, cx);
        let is_pending = |thread: &_| There::of(thread).is_some_and(|there| there.pending);
        let (pending, threads): (Vec<_>, Vec<_>) = full.threads.into_iter().partition(is_pending);
        full.threads = threads;
        self.keep_resolving(&mut full);
        self.match_replies(&mut full);
        let read = pending.into_iter().filter_map(|thread| {
            let unsent = UnsentComment {
                thread,
                answers: None,
                code: None,
                included: true,
                changes: None,
            };
            Some((There::of(&unsent.thread)?, unsent))
        });
        let mut read: Vec<_> = read.chain(waiting_replies_in(&full)).collect();
        let known = self.pending.iter().filter_map(|it| it.there.as_ref());
        let known: HashSet<_> = known.map(|there| there.id.clone()).collect();
        // The person changes a comment and GitHub saves the change, but its answer gets lost. If they
        // then send the review from GitHub's site, the changed comment is out, and saving it again
        // would post it twice.
        let sent = full.threads.iter().flat_map(|thread| &thread.comments);
        let sent = sent.filter_map(|it| Some((&it.on_forge.as_ref()?.id, it.text.trim())));
        let sent: HashMap<_, _> = sent.collect();
        let head = &full.pull.head_commit;
        self.pending.retain_mut(|comment| {
            let was_saved = comment.is_saved();
            let maybe = comment.maybe.take();
            let at = read
                .iter()
                .position(|(there, unsent)| match &comment.there {
                    Some(mine) => there.id == mine.id,
                    None => {
                        let same = comment.unsent.answers == unsent.answers
                            && maybe.as_ref() == Some(&there.said);
                        same && !known.contains(&there.id)
                    }
                });
            let Some((there, unsent)) = at.map(|at| read.remove(at)) else {
                let sent = comment.there.take().and_then(|there| sent.get(&there.id));
                let is_sent = sent.is_some_and(|text| *text == comment.here().text);
                return !(was_saved || comment.deleted || is_sent);
            };
            let is_reply = unsent.answers.is_some();
            let differs = there.said != comment.here() || comment.commit != *head;
            // Undoing the deletion of a reply makes GitHub save it anew, after the others in its
            // thread. Taking GitHub's version of each reply puts it in that place here too.
            if was_saved && (differs || is_reply) {
                comment.unsent.thread = unsent.thread;
                comment.unsent.code = None;
                comment.commit.clone_from(head);
            }
            comment.there = Some(there);
            true
        });
        for (there, unsent) in read {
            self.add(unsent, full.pull.head_commit.clone(), Some(there));
        }
        self.take_replies_without_a_thread(&mut full);
        self.show(full);
        cx.notify();
    }

    fn call_read(&self, cx: &mut App) -> Task<Result<PullRequest>> {
        let (repository, number) = (self.repository.clone(), self.known.pull().number);
        self.call(
            "Couldn't read the pull request",
            move |forge| forge.pull_request(&repository, number),
            cx,
        )
    }

    fn call<T: Send + 'static>(
        &self,
        failure: &'static str,
        work: impl FnOnce(&(dyn ForgeBackend + 'static)) -> Result<T> + Send + 'static,
        cx: &mut App,
    ) -> Task<Result<T>> {
        self.backend.call(Failure::quiet(failure), work, cx)
    }
}

fn thread_of<'a>(full: &'a mut PullRequest, id: &ForgeId) -> Option<&'a mut ReviewThread> {
    let mut threads = full.threads.iter_mut();
    threads.find(|thread| (thread.on_forge.as_ref()).is_some_and(|on_forge| on_forge.id == *id))
}

/// `None` when trying again by itself wouldn't help.
fn again_after(error: &anyhow::Error) -> Option<Duration> {
    if let Some(WriteProblem::Unanswered) = error.downcast_ref() {
        return Some(SAVE_AGAIN_AFTER);
    }
    match error.downcast_ref()? {
        ForgeProblem::Offline => Some(SAVE_AGAIN_AFTER),
        ForgeProblem::RateLimited { until, .. } => {
            let left = until.duration_since(clock::now()).unwrap_or_default();
            Some(left.max(SAVE_AGAIN_AFTER))
        }
        _ => None,
    }
}

#[cfg(any(test, feature = "fixtures"))]
mod samples;
