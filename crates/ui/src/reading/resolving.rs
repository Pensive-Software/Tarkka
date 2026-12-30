//! Resolving and reopening the threads of a pull request, from the page and from the comments list.

use gpui::{Context, Window};
use model::{LivePullRequest, WriteProblem};

use super::{
    ReadingView, ToggleResolved,
    comments::{Comment, CommentId, Status},
    saving::why_not_done,
};

impl Comment {
    /// Whether GitHub lets the person resolve this thread, or reopen it if it's resolved.
    pub fn can_resolve(&self) -> bool {
        let on_forge = self.thread.on_forge.as_ref();
        self.status == Status::OnForge && on_forge.is_some_and(|it| it.can_resolve)
    }

    /// Notes why GitHub couldn't resolve or reopen this thread, and forgets that once GitHub has.
    pub(super) fn note_not_resolved(&mut self, forge: &LivePullRequest) {
        let thread = self.thread.on_forge.as_ref();
        let error = thread.and_then(|thread| forge.not_resolved(&thread.id));
        if error.is_some() == self.not_resolved.is_some() {
            return;
        }
        self.not_resolved = error.map(|error| {
            let done = match self.thread.resolved {
                true => "reopened",
                false => "resolved",
            };
            let may_be_done = error.downcast_ref() == Some(&WriteProblem::Unanswered);
            why_not_done(error, done, may_be_done, forge.repository())
        });
        if self.not_resolved.is_some() {
            // A closed thread only shows that something went wrong. Open, it shows why.
            self.state.set_open(true);
        }
        self.state.rewritten();
    }
}

impl ReadingView {
    /// Resolves an open thread, or reopens a resolved one. A thread that was just resolved stays in
    /// its place until the page closes, so someone who clicked by mistake can reopen it there.
    pub(super) fn turn_resolved(&mut self, id: CommentId, cx: &mut Context<Self>) {
        let (Some(pull_request), Some(comment)) = (&self.pull_request, self.comments.get_mut(id))
        else {
            return;
        };
        let Some(on_forge) = &comment.thread.on_forge else {
            return;
        };
        let resolved = !comment.thread.resolved;
        comment.stays = true;
        comment.state.set_open(!resolved);
        let thread = on_forge.id.clone();
        (pull_request.forge).update(cx, |forge, cx| forge.set_resolved(&thread, resolved, cx));
    }

    /// The key for this works on the thread that's selected in the comments list.
    pub(super) fn toggle_resolved(
        &mut self,
        _: &ToggleResolved,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self
            .chosen_comment()
            .filter(|comment| comment.can_resolve())
        {
            Some(comment) => self.turn_resolved(comment.id, cx),
            None => cx.propagate(),
        }
    }
}

#[cfg(test)]
mod tests;
