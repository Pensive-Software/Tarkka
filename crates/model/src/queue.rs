//! Runs a model's writes one at a time, so two can't overlap.

use std::{cell::Cell, rc::Rc};

use gpui::{AsyncApp, Context, Task, WeakEntity};

/// A model's jobs, run one at a time in the order they were pushed. Dropping it cancels the job
/// running and every one waiting.
#[derive(Default)]
pub(crate) struct Queue {
    last: Option<Task<()>>,
    /// Jobs pushed that haven't finished.
    unfinished: Rc<Cell<usize>>,
    /// Whether the model is notified once its last job finishes.
    notifies_when_idle: bool,
}

impl Queue {
    /// A queue that notifies its model once the last job pushed finishes, for an observer that
    /// waits on [`Self::is_busy`].
    pub(crate) fn notifying_when_idle() -> Self {
        Self {
            notifies_when_idle: true,
            ..Self::default()
        }
    }

    /// Runs `job` once every job pushed before it has finished.
    pub(crate) fn push<M: 'static>(
        &mut self,
        job: impl AsyncFnOnce(WeakEntity<M>, &mut AsyncApp) + 'static,
        cx: &mut Context<M>,
    ) {
        let previous = self.last.take();
        let unfinished = self.unfinished.clone();
        unfinished.set(unfinished.get() + 1);
        let notifies_when_idle = self.notifies_when_idle;
        self.last = Some(cx.spawn(async move |this: WeakEntity<M>, cx| {
            if let Some(previous) = previous {
                previous.await;
            }
            job(this.clone(), cx).await;
            unfinished.set(unfinished.get() - 1);
            if notifies_when_idle && unfinished.get() == 0 {
                this.update(cx, |_, cx| cx.notify()).ok();
            }
        }));
    }

    /// Whether a job is running or waiting.
    pub(crate) fn is_busy(&self) -> bool {
        self.unfinished.get() > 0
    }
}

#[cfg(test)]
mod tests;
