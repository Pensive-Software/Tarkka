//! Resolving the threads on a pull request and reopening them, from the page or the list, and
//! wording why the forge didn't take that.

use gpui::{Context, SharedString, Window};
use model::WriteProblem;

use super::{
    ReadingView, ToggleResolved,
    comments::{Comment, CommentId, Status},
    saving::{Failed, Saving, refusal},
};

impl Comment {
    /// Whether the person may resolve it, or reopen it once it's resolved.
    pub fn can_resolve(&self) -> bool {
        let on_forge = self.thread.on_forge.as_ref();
        self.status == Status::OnForge && on_forge.is_some_and(|it| it.can_resolve)
    }
}

impl ReadingView {
    /// Resolves a thread, or reopens it when it's resolved. It stays where it is until the page
    /// closes, so a wrong click is easy to take back.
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

    /// Does it to the one chosen in the list.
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

    /// Says on each thread why it couldn't be resolved or reopened.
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
                    // Closed, it only shows that something is wrong.
                    comment.state.set_open(true);
                    let why = why_not(error, comment.thread.resolved, forge.repository());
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

/// `resolved` is what the thread still is.
fn why_not(
    error: &anyhow::Error,
    resolved: bool,
    repository: &model::ForgeRepository,
) -> SharedString {
    let done = if resolved { "reopened" } else { "resolved" };
    let is_it = match error.downcast_ref() {
        Some(WriteProblem::Gone) => return "GitHub no longer has this comment".into(),
        Some(WriteProblem::Unanswered) => "may not be",
        _ => "isn't",
    };
    match refusal(error, repository) {
        Some((why, None)) => format!("{why}, so this {is_it} {done}"),
        Some((why, Some(advice))) => format!("{why}, so this {is_it} {done}. {advice}"),
        None => format!("GitHub didn't take this: {error:#}"),
    }
    .into()
}

#[cfg(test)]
mod tests;
