//! What a slow forge or one that refuses does, for mocks and tests.

use futures::channel::oneshot;

use super::*;

impl LivePullRequest {
    /// Keeps the calls made from now on waiting until what it gives is dropped.
    pub fn hold(&mut self, cx: &mut Context<Self>) -> oneshot::Sender<()> {
        let (held, let_go) = oneshot::channel();
        self.queue.push(
            async move |_, _| {
                let_go.await.ok();
            },
            cx,
        );
        held
    }

    /// As when the forge answers with `error` to saving the comment written last.
    pub fn refuse(&mut self, error: anyhow::Error, cx: &mut Context<Self>) {
        if let Some(last) = self.pending.last() {
            self.fail(last.id, NewComment::default(), error, cx);
        }
    }

    /// As when the forge answers with `error` to resolving the thread that was resolved last.
    pub fn refuse_resolving(&mut self, error: anyhow::Error, cx: &mut Context<Self>) {
        if let Some((thread, resolved)) = self.last_resolving() {
            self.resolve_answered(&thread, resolved, Err(error), cx);
        }
    }

    /// Has the reply that was started last fail with `error`, as if GitHub had refused it.
    pub fn refuse_reply(&mut self, error: anyhow::Error, cx: &mut Context<Self>) {
        if let Some(thread) = self.replies.last().map(|reply| reply.thread.clone()) {
            self.reply_ended(&thread, Some(error), cx);
        }
    }

    /// As when GitHub answers with `error` to deleting the reply that was deleted last.
    pub fn refuse_deleting_reply(&mut self, error: anyhow::Error, cx: &mut Context<Self>) {
        if let Some(id) = self.deletions.last().map(|deletion| deletion.id.clone()) {
            self.deletion_answered(&id, Err(error), cx);
        }
    }

    /// As when the forge answers with `error` to sending the review.
    pub fn refuse_review(&mut self, error: anyhow::Error, cx: &mut Context<Self>) {
        self.review.failed = Some(error);
        cx.notify();
    }
}
