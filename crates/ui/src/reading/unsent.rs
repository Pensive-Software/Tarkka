//! Keeps the comments that weren't sent when their page closes, and puts them back on their lines
//! when it opens again.

use gpui::{App, Context};
use model::{CommentedCode, CommentsOn, PendingId, UnsentComment, UnsentPage};

use super::{
    ReadingView, Subject, all_unsent,
    comments::{Code, Comment, CommentId, your_thread},
    texts::{Moves, Texts},
};

/// What the page keeps its unsent comments under.
pub(super) struct Keeping {
    pub on: CommentsOn,
    /// Those from when it was open before, until its files are there.
    waiting: Vec<UnsentComment>,
}

impl ReadingView {
    /// Brings back the comments that weren't sent when `on` was open before, and keeps them again
    /// when it closes.
    pub fn keeps_unsent(mut self, on: CommentsOn, cx: &mut Context<Self>) -> Self {
        let waiting = (self.projects).update(cx, |projects, _| projects.take_unsent(&on));
        self.keeping = Some(Keeping { on, waiting });
        all_unsent::opened(cx);
        // Runs once the update that closed the page ends.
        cx.on_release(|this, cx| {
            if let Some(page) = this.unsent_page(cx) {
                this.projects
                    .update(cx, |projects, _| projects.keep_unsent(page));
            }
        })
        .detach();
        self
    }

    /// Whether its comments are still there when it opens again.
    pub(super) fn is_kept(&self) -> bool {
        self.keeping.is_some()
    }

    /// What would be lost with the page, where what's still being written counts as a comment.
    /// `None` when that's nothing. A pull request's review has the ones that were added.
    pub(super) fn unsent_page(&self, cx: &App) -> Option<UnsentPage> {
        let keeping = self.keeping.as_ref()?;
        let mut comments = keeping.waiting.clone();
        if !self.saves_comments() {
            comments.extend(self.comments.unsent().map(|comment| self.kept(comment)));
        }
        comments.extend(self.kept_draft(cx));
        (!comments.is_empty()).then(|| UnsentPage {
            on: keeping.on.clone(),
            title: match &self.subject {
                Subject::PullRequest { title, .. } | Subject::Commit { title, .. } => title.clone(),
                Subject::Uncommitted => String::new(),
            },
            summary: None,
            comments,
        })
    }

    /// The comment being changed when nothing else is typed to take its place.
    pub(super) fn kept_draft(&self, cx: &App) -> Option<UnsentComment> {
        let writing = self.writing.as_ref()?;
        let was = writing.was();
        let new = self.draft(cx).filter(|draft| {
            let same =
                was.is_some_and(|was| was.text() == draft.text && was.thread.place == draft.place);
            !draft.text.is_empty() && !same
        });
        let Some(draft) = new else {
            let was = was.filter(|_| !self.saves_comments());
            return was.map(|was| self.kept(was));
        };
        Some(UnsentComment {
            code: self.commented_code(Some(writing.target().file()), draft.code.as_ref()),
            thread: your_thread(draft.path, draft.place, draft.text),
            included: true,
            answers: None,
            changes: was.and_then(|was| was.pending),
        })
    }

    pub(super) fn kept(&self, comment: &Comment) -> UnsentComment {
        UnsentComment {
            thread: comment.thread.clone(),
            code: self.commented_code(comment.file, comment.code.as_ref()),
            included: comment.included,
            answers: None,
            changes: None,
        }
    }

    fn commented_code(&self, file: Option<usize>, code: Option<&Code>) -> Option<CommentedCode> {
        let (old, new) = self.files[file?].texts.clone()?.into_sides();
        let code = code?;
        Some(CommentedCode {
            lines: code.lines.clone(),
            diff: code.diff.clone(),
            old,
            new,
        })
    }

    /// Keeps a comment that isn't finished until [`Self::restore_unsent`] can put it back on the page.
    pub(super) fn put_aside(&mut self, draft: Option<UnsentComment>) {
        if let Some(keeping) = &mut self.keeping {
            keeping.waiting.splice(0..0, draft);
        }
    }

    /// Call it once the files are on the page. What changed since can have moved a comment's
    /// lines, or replaced them. One on a file that couldn't be read waits until it is.
    pub(super) fn restore_unsent(&mut self, cx: &mut Context<Self>) {
        let Some(keeping) = &mut self.keeping else {
            return;
        };
        let waiting = std::mem::take(&mut keeping.waiting);
        let mut drafts = usize::from(self.writing.is_none());
        let (mut restored, mut waits) = (Vec::new(), Vec::new());
        for unsent in waiting {
            let file = self.file_at(&unsent.thread.path);
            let unreadable = file.is_some_and(|file| self.files[file].file.failed.is_some());
            // Only what was still being written waits on a pull request, and the box has room for
            // one.
            if unreadable || (self.saves_comments() && std::mem::take(&mut drafts) == 0) {
                waits.push(unsent);
                continue;
            }
            let changes = unsent.changes;
            restored.push((self.place_unsent(file, unsent, cx), changes));
        }
        if let Some(keeping) = &mut self.keeping {
            keeping.waiting = waits;
        }
        if restored.is_empty() {
            return;
        }
        self.lay_out();
        let ids: Vec<_> = restored.iter().map(|(id, _)| *id).collect();
        self.judge(&ids, cx);
        if self.saves_comments() {
            for (id, changes) in restored {
                self.write_again(id, changes, cx);
            }
        }
    }

    /// Puts what comment `id` says back in the box, since it was never added. On old code there's
    /// no place for the box, so there it stays a comment, which the forge isn't asked to take.
    fn write_again(&mut self, id: CommentId, changes: Option<PendingId>, cx: &mut Context<Self>) {
        let Some(comment) = self.comments.get(id) else {
            return;
        };
        let Some(target) = comment.target() else {
            return self.save(id, true, cx);
        };
        let text = comment.text();
        self.comments.remove(id);
        let was = changes.and_then(|changes| Some(self.comments.pending(changes)?.id));
        let was = was.and_then(|was| self.comments.remove(was));
        self.open_box(target, text, was, cx);
        self.lay_out();
    }

    /// Where the lines of `file` went since `code` was as it says.
    pub(super) fn moves_since(&self, code: &CommentedCode, file: usize) -> Moves {
        let from = Texts::new(code.old.clone(), code.new.clone());
        Moves::new(from, self.files[file].texts.clone().unwrap_or_default())
    }

    /// Puts it on its lines in `file`, wherever they are by now. Lay out the page and judge the
    /// comments there after.
    pub(super) fn place_unsent(
        &mut self,
        file: Option<usize>,
        unsent: UnsentComment,
        cx: &App,
    ) -> CommentId {
        let moves = unsent.code.as_ref().zip(file);
        let moves = moves.map(|(code, file)| self.moves_since(code, file));
        let comments = &mut self.comments;
        let comment = comments.add_unsent(file, unsent.thread, unsent.included);
        comment.code = unsent.code.map(|code| Code {
            lines: code.lines,
            diff: code.diff,
        });
        match (moves, file) {
            (Some(moves), Some(file)) => comment.follow_lines(&moves, &mut self.files[file], cx),
            (_, Some(file)) => self.files[file].reveal_place(&comment.thread.place, cx),
            (_, None) => comment.outdate(),
        }
        comment.id
    }
}

#[cfg(test)]
mod tests;
