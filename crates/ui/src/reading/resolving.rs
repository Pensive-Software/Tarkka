//! Resolving and reopening the threads of a pull request, from the page and from the comments list.

use gpui::{Context, Window};
use model::WriteProblem;

use super::{
    ReadingView, ToggleResolved,
    comments::{Comment, CommentId, Status},
    saving::{Failed, Saving, why_not_done},
};

impl Comment {
    /// Whether GitHub lets the person resolve this thread, or reopen it if it's resolved.
    pub fn can_resolve(&self) -> bool {
        let on_forge = self.thread.on_forge.as_ref();
        self.status == Status::OnForge && on_forge.is_some_and(|it| it.can_resolve)
    }
}

impl ReadingView {
    /// Resolves an open thread, or reopens a resolved one. A thread that was just resolved stays in
    /// its place until the page closes, so someone who clicked by mistake can reopen it there.
    pub(super) fn turn_resolved(&mut self, id: CommentId, cx: &mut Context<Self>) {
        let (Some(reader), Some(comment)) = (&self.reader, self.comments.get_mut(id)) else {
            return;
        };
        let Some(on_forge) = &comment.thread.on_forge else {
            return;
        };
        let resolved = !comment.thread.resolved;
        comment.stays = true;
        comment.state.set_open(!resolved);
        let thread = on_forge.id.clone();
        (reader.forge).update(cx, |forge, cx| forge.set_resolved(&thread, resolved, cx));
    }

    /// The key for this works on the thread that's selected in the comments list.
    pub(super) fn toggle_resolved(
        &mut self,
        _: &ToggleResolved,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chosen = (self.comment_list.chosen()).and_then(|id| self.comments.get(id));
        match chosen.filter(|comment| comment.can_resolve()) {
            Some(comment) => self.turn_resolved(comment.id, cx),
            None => cx.propagate(),
        }
    }

    /// Shows on each thread why GitHub couldn't resolve or reopen it, and removes that once GitHub
    /// has.
    pub(super) fn show_not_resolved(&mut self, cx: &mut Context<Self>) {
        let Some(reader) = &self.reader else {
            return;
        };
        let forge = reader.forge.read(cx);
        let mut changed = false;
        for comment in self.comments.iter_mut() {
            let thread = comment.thread.on_forge.as_ref();
            let Some(thread) = thread.filter(|_| comment.status == Status::OnForge) else {
                continue;
            };
            let error = forge.not_resolved(&thread.id);
            if error.is_some() == matches!(comment.saving, Saving::Failed(_)) {
                continue;
            }
            comment.saving = match error {
                Some(error) => {
                    // A closed thread only shows that something went wrong. Open, it shows why.
                    comment.state.set_open(true);
                    let done = match comment.thread.resolved {
                        true => "reopened",
                        false => "resolved",
                    };
                    let may_be_done = error.downcast_ref() == Some(&WriteProblem::Unanswered);
                    let why = why_not_done(error, done, may_be_done, forge.repository());
                    Saving::Failed(Failed::told(why))
                }
                None => Saving::Saved,
            };
            comment.state.rewritten();
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests;
