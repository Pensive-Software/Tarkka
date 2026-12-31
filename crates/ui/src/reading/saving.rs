//! Shows the comments of the pull request's review that aren't sent, tells the review what's
//! written here, and words why one of them isn't saved.

use std::time::Duration;

use anyhow::Error;
use components::SENT_FOR;
use gpui::{App, Context, Entity, SharedString, Task};
use model::{
    ForgeId, ForgeRepository, LivePullRequest, NotSaved, PendingComment, ReviewPlace, TokenSource,
    WriteProblem,
};

use super::{
    ReadingView,
    comments::{Comment, CommentId, text_of},
    loading::Loading,
};
use crate::{change_after, sign_in, slow_load::SLOW};

/// What a comment's card says about where it is.
#[derive(Default)]
pub(super) enum Saving {
    /// The forge has it as it is here, or there's no forge.
    #[default]
    Saved,
    /// Not long enough to say so.
    Started {
        _slow: Task<()>,
    },
    Slow,
    /// The person's reply just went out. Its thread says so until `_over` ends.
    ReplySent {
        reply: ForgeId,
        _over: Task<()>,
    },
    Failed(Failed),
}

/// How saving a comment goes, or sending a reply to it, as [`LivePullRequest`] has it. [`Saving`] also
/// says how long that has been so.
enum Progress {
    Running,
    Failed(Failed),
    Done,
}

pub(super) struct Failed {
    pub why: SharedString,
    /// What can help.
    pub fix: Option<Fix>,
    /// Whether it was being deleted, so it's still on the forge.
    pub deleting: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Fix {
    Again,
    OnFile,
    ShowCommits,
}

impl Fix {
    pub fn label(self) -> &'static str {
        match self {
            Self::Again => "Try again",
            Self::OnFile => "Add to the file",
            Self::ShowCommits => "Show them",
        }
    }
}

impl ReadingView {
    /// Has the review take the comment as it is here. Does nothing where there's no forge.
    /// `moved` is whether it's on other lines than before.
    pub(super) fn save(&mut self, id: CommentId, moved: bool, cx: &mut Context<Self>) {
        let (Some(pull_request), Some(comment)) = (&self.pull_request, self.comments.get(id))
        else {
            return;
        };
        let (pending, unsent) = (comment.pending, self.kept(comment));
        let commit = pull_request.commits.head.clone();
        let pending = (pull_request.forge).update(cx, |forge, cx| {
            forge.put(pending, unsent, commit, moved, cx)
        });
        if let Some(comment) = self.comments.get_mut(id) {
            comment.pending = Some(pending);
        }
    }

    pub(super) fn fix(&mut self, id: CommentId, fix: Fix, cx: &mut Context<Self>) {
        match fix {
            Fix::Again => self.save_again(id, cx),
            Fix::OnFile => self.add_to_file(id, cx),
            Fix::ShowCommits => self.show_commits(cx),
        }
    }

    fn save_again(&mut self, id: CommentId, cx: &mut Context<Self>) {
        let Some(comment) = self.comments.get(id) else {
            return;
        };
        if matches!(&comment.saving, Saving::Failed(failed) if failed.deleting) {
            return self.delete_comment(id, cx);
        }
        if let (Some(pull_request), Some(pending)) = (&self.pull_request, comment.pending) {
            (pull_request.forge).update(cx, |forge, cx| forge.try_again(pending, cx));
        }
    }

    /// Tells the review which comments are ticked.
    pub(super) fn mark_pending(&self, cx: &mut Context<Self>) {
        if let Some(pull_request) = &self.pull_request {
            let unsent = self.comments.unsent();
            let marks = unsent.filter_map(|it| Some((it.pending?, it.included)));
            (pull_request.forge).update(cx, |forge, cx| forge.mark(marks, cx));
        }
    }

    /// Has the page show the review as it is now, whether that changed here or on another page.
    /// What's being changed here waits until that ends.
    pub(super) fn show_pending(&mut self, cx: &mut Context<Self>) {
        let done = matches!(self.loading, Loading::Done { .. });
        let Some(pull_request) = self.pull_request.as_ref().filter(|_| done) else {
            return;
        };
        let (forge, commit) = (
            pull_request.forge.clone(),
            pull_request.commits.head.clone(),
        );
        let writing = self.writing.as_ref();
        let changing = writing.and_then(|writing| writing.was()?.pending);
        let review = forge.read(cx);
        let pending = || (review.pending()).filter(|pending| changing != Some(pending.id));

        let gone = |known| review.pending().all(|pending| pending.id != known);
        let any_gone = self.comments.remove_pending(gone);
        let mut placed = Vec::new();
        for pending in pending() {
            let on_page = pending.commit == commit;
            if let Some(comment) = self.comments.pending(pending.id) {
                if self.is_current(comment, pending, on_page) {
                    continue;
                }
                let id = comment.id;
                self.comments.remove(id);
            }
            placed.extend(self.place(pending, on_page, cx));
        }
        if any_gone || !placed.is_empty() {
            self.lay_out_in_place();
            self.judge(&placed, cx);
        }
        for comment in self.comments.iter_mut() {
            if let Some(pending) = pending().find(|it| Some(it.id) == comment.pending) {
                comment.included = pending.unsent.included;
            }
        }
        // The review has the lines of an older commit for these.
        let older = pending().filter(|it| review.head() == commit && it.commit != commit);
        let older = older.filter_map(|it| Some(self.comments.pending(it.id)?.id));
        let older: Vec<_> = older.collect();

        self.show_saving(&forge, cx);
        for id in older {
            self.save(id, true, cx);
        }
        cx.notify();
    }

    /// Has each comment say how it goes with saving it, replying to it and resolving it.
    fn show_saving(&mut self, forge: &Entity<LivePullRequest>, cx: &mut Context<Self>) {
        for comment in self.comments.iter_mut() {
            comment.note_not_resolved(forge.read(cx));
            let id = comment.id;
            let was_running = matches!(comment.saving, Saving::Started { .. } | Saving::Slow);
            let had_failed = matches!(comment.saving, Saving::Failed(_));
            comment.saving = match comment.progress(forge.read(cx)) {
                Progress::Running if was_running => continue,
                Progress::Running => Saving::Started {
                    _slow: Self::change_saving_after(SLOW, id, Saving::Slow, cx),
                },
                Progress::Failed(failed) => Saving::Failed(failed),
                Progress::Done if was_running => match comment.sent_reply(forge.read(cx)) {
                    Some(reply) => Saving::ReplySent {
                        reply,
                        _over: Self::change_saving_after(SENT_FOR, id, Saving::Saved, cx),
                    },
                    None => Saving::Saved,
                },
                Progress::Done if had_failed => Saving::Saved,
                Progress::Done => continue,
            };
            comment.state.rewritten();
        }
    }

    /// Why GitHub couldn't do what the person last asked of `comment`.
    pub(super) fn problem(&self, comment: &Comment, cx: &App) -> Option<SharedString> {
        if let Saving::Failed(failed) = &comment.saving {
            return Some(failed.why.clone());
        }
        let not_resolved = comment.not_resolved.clone();
        let reply_problem = self.reply_problem(comment, cx);
        // The reply box takes the place of the Resolve button, so with the box open, the reply was
        // tried last.
        match self.box_on(comment).is_some() {
            true => reply_problem.or(not_resolved),
            false => not_resolved.or(reply_problem),
        }
    }

    /// Whether `comment` says what it does in the review, and is on the lines it's on there, as far
    /// as there's telling.
    fn is_current(&self, comment: &Comment, pending: &PendingComment, on_page: bool) -> bool {
        let (unsent, place) = (&pending.unsent, &comment.thread.place);
        let in_place = match (&unsent.code, comment.file) {
            _ if on_page => {
                matches!(place, ReviewPlace::Outdated(_)) || *place == unsent.thread.place
            }
            (Some(code), Some(file)) => {
                let lines = self.moves_since(code, file).follow_all(&code.lines);
                let ends = lines.and_then(|lines| Some((*lines.first()?, *lines.last()?)));
                ends == comment.lines()
            }
            _ if unsent.thread.place == ReviewPlace::File => comment.is_on_file(),
            _ => return true,
        };
        in_place && comment.text() == text_of(&unsent.thread)
    }

    /// Puts a comment on the page, or leaves it out while there's no telling where it goes.
    fn place(&mut self, pending: &PendingComment, on_page: bool, cx: &App) -> Option<CommentId> {
        // Deleting it failed.
        if let Some(comment) = self.dropped.take_comment(pending.id) {
            let id = comment.id;
            self.comments.restore(comment);
            return Some(id);
        }
        let file = self.file_at(&pending.unsent.thread.path);
        let unreadable = file.is_some_and(|file| self.files[file].file.failed.is_some());
        let placeable = on_page
            || pending.unsent.code.is_some()
            || pending.unsent.thread.place == ReviewPlace::File;
        if unreadable || !placeable {
            return None;
        }
        let id = self.place_unsent(file, pending.unsent.clone(), cx);
        if let Some(comment) = self.comments.get_mut(id) {
            comment.pending = Some(pending.id);
        }
        Some(id)
    }

    pub(super) fn change_saving_after(
        duration: Duration,
        id: CommentId,
        saving: Saving,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let change = move |this: &mut Self| {
            if let Some(comment) = this.comments.get_mut(id) {
                comment.saving = saving;
                comment.state.rewritten();
            }
        };
        change_after(duration, change, cx)
    }
}

/// Why the forge refused something of the person's, which what that leaves can follow, and what
/// they can do about it. `None` where the reason depends on what it was.
pub(super) fn refusal(
    error: &Error,
    repository: &ForgeRepository,
) -> Option<(SharedString, Option<&'static str>)> {
    if let Some(problem) = error.downcast_ref() {
        return Some((sign_in::title(problem, Some(repository)), None));
    }
    Some(match error.downcast_ref()? {
        WriteProblem::Unanswered => ("GitHub didn't answer".into(), None),
        WriteProblem::ReadOnly {
            token: TokenSource::Variable(name),
        } => (
            format!("The token in {name} can only read").into(),
            Some("Set one that can write and reopen Tarkka."),
        ),
        WriteProblem::ReadOnly {
            token: TokenSource::Cli,
        } => (
            "Your GitHub sign-in can only read".into(),
            Some("Sign in again to let it write."),
        ),
        WriteProblem::NewerCommits => ("There are newer commits".into(), None),
        WriteProblem::MergesOtherwise => (
            "Its base, stack or merge queue changed".into(),
            Some("Look at what merges now, then try again."),
        ),
        WriteProblem::Gone => ("GitHub no longer has this pull request".into(), None),
        WriteProblem::NoPlace => return None,
    })
}

/// Says why GitHub didn't do what the person asked of a thread, such as "Can't reach GitHub, so this
/// isn't resolved". `done` is the "resolved" in that. With `may_be_done` it says "might not have been"
/// in place of "isn't".
pub(super) fn why_not_done(
    error: &Error,
    done: &str,
    may_be_done: bool,
    repository: &ForgeRepository,
) -> SharedString {
    if let Some(WriteProblem::Gone) = error.downcast_ref() {
        return "GitHub no longer has this comment".into();
    }
    why_not(error, done, may_be_done, repository)
}

/// The same for something other than a thread.
pub(super) fn why_not(
    error: &Error,
    done: &str,
    may_be_done: bool,
    repository: &ForgeRepository,
) -> SharedString {
    let is_it = if may_be_done {
        "might not have been"
    } else {
        "isn't"
    };
    match refusal(error, repository) {
        Some((why, None)) => format!("{why}, so this {is_it} {done}"),
        Some((why, Some(advice))) => format!("{why}, so this {is_it} {done}. {advice}"),
        None => format!("GitHub didn't take this: {error:#}"),
    }
    .into()
}

impl Comment {
    fn progress(&self, forge: &LivePullRequest) -> Progress {
        let mut pending = forge.pending();
        let running = match pending.find(|pending| Some(pending.id) == self.pending) {
            Some(pending) => match &pending.failed {
                Some(failed) => return Progress::Failed(Failed::new(pending, failed, forge)),
                None => !pending.is_saved(),
            },
            None => self.is_sending_reply(),
        };
        match running {
            true => Progress::Running,
            false => Progress::Done,
        }
    }
}

impl Failed {
    fn new(pending: &PendingComment, failed: &NotSaved, forge: &LivePullRequest) -> Self {
        let done = match failed.deleting {
            true => "deleted",
            false => "saved",
        };
        let is_it = match failed.unsure {
            true => "might not have been",
            false => "isn't",
        };
        let isn_t = |why: &str| format!("{why}, so this {is_it} {done}");
        let (error, place) = (&failed.error, &pending.unsent.thread.place);
        let is_on_file = matches!(place, ReviewPlace::File);
        let fix = match error.downcast_ref() {
            Some(WriteProblem::NoPlace) if !is_on_file => Some(Fix::OnFile),
            Some(WriteProblem::NewerCommits) => Some(Fix::ShowCommits),
            Some(WriteProblem::NoPlace | WriteProblem::Gone) => None,
            _ => Some(Fix::Again),
        };
        let why = match (refusal(error, forge.repository()), error.downcast_ref()) {
            (Some((why, None)), _) => isn_t(&why),
            (Some((why, Some(advice))), _) => format!("{}. {advice}", isn_t(&why)),
            (None, Some(WriteProblem::NoPlace)) => match place {
                ReviewPlace::Outdated(_) => {
                    "The code it's on changed, so GitHub can't take it".into()
                }
                ReviewPlace::File => isn_t("The pull request no longer changes this file"),
                ReviewPlace::Lines { .. } => {
                    let reach = forge.comment_reach();
                    isn_t(&format!(
                        "GitHub only takes comments within {reach} lines of a change"
                    ))
                }
            },
            (None, _) => format!("GitHub didn't take this: {error:#}"),
        };
        Self {
            why: why.into(),
            fix,
            deleting: failed.deleting,
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
