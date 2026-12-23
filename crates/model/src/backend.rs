//! How a model reaches an I/O backend: each call runs off the UI thread, and a failure is reported
//! to the notices before the model sees it.

use std::{cell::RefCell, fmt::Debug, hash::Hash, rc::Rc, sync::Arc};

use anyhow::Result;
use futures::channel::oneshot;
use gpui::{App, SharedString, Task};

use crate::{Claims, Notice, Notices, Origin};

/// A model holds this instead of the backend itself, so no call can skip the report.
#[derive(Debug)]
pub struct Backend<B: ?Sized> {
    backend: Arc<B>,
    /// What a failure is blamed on, unless it's a [`crate::FixtureGap`].
    origin: Origin,
}

impl<B: ?Sized> Clone for Backend<B> {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            origin: self.origin,
        }
    }
}

impl<B: ?Sized + Send + Sync + 'static> Backend<B> {
    pub fn new(backend: Arc<B>, origin: Origin) -> Self {
        Self { backend, origin }
    }

    /// Runs `work` on the background executor. A failure is reported as `failure` says, such as
    /// under "Couldn't open ~/code/harbor", and still returned, for a view that also shows it on
    /// a control.
    pub fn call<T: Send + 'static>(
        &self,
        failure: impl Into<Failure>,
        work: impl FnOnce(&B) -> Result<T> + Send + 'static,
        cx: &mut App,
    ) -> Task<Result<T>> {
        let backend = self.backend.clone();
        let running = cx
            .background_executor()
            .spawn(async move { work(&backend) });
        self.report(failure.into(), running, cx)
    }

    /// Runs `work` as [`Self::call`] does, once all that was given to `turns` before it is done.
    pub(crate) fn call_in_turn<T: Send + 'static>(
        &self,
        failure: impl Into<Failure>,
        turns: &Turns,
        work: impl FnOnce(&B) -> Result<T> + Send + 'static,
        cx: &mut App,
    ) -> Task<Result<T>> {
        let backend = self.backend.clone();
        let (done, result) = oneshot::channel();
        let mut last = turns.last.borrow_mut();
        let before = last.take();
        *last = Some(cx.background_executor().spawn(async move {
            if let Some(before) = before {
                before.await;
            }
            done.send(work(&backend)).ok();
        }));
        self.report(failure.into(), async move { result.await? }, cx)
    }

    /// Calls `work`, which returns at once with what to wait for, such as an answer from a
    /// thread of the backend's own, and reports a failure as [`Self::call`] does.
    pub fn wait<T: 'static, F: Future<Output = Result<T>> + 'static>(
        &self,
        failure: impl Into<Failure>,
        work: impl FnOnce(&B) -> F,
        cx: &mut App,
    ) -> Task<Result<T>> {
        let running = work(&self.backend);
        self.report(failure.into(), running, cx)
    }

    fn report<T: 'static>(
        &self,
        failure: Failure,
        running: impl Future<Output = Result<T>> + 'static,
        cx: &mut App,
    ) -> Task<Result<T>> {
        let origin = self.origin;
        cx.spawn(async move |cx| {
            let result = running.await;
            if let Err(error) = &result {
                let quiet = failure.quiet.is_some_and(|quiet| quiet());
                let notice = Notice::failed(failure.title, origin, error);
                cx.update(|cx| {
                    Notices::global(cx).update(cx, |notices, cx| match (quiet, failure.replaces) {
                        (true, true) => notices.replace_shown(notice, cx),
                        (true, false) => notices.report_shown(notice, cx),
                        (false, _) => notices.report(notice, cx),
                    })
                });
            }
            result
        })
    }
}

/// Calls to a backend that run one at a time, in the order they were made. They need nothing of
/// the UI thread, so they still finish while the app quits.
#[derive(Clone, Default)]
pub(crate) struct Turns {
    last: Rc<RefCell<Option<Task<()>>>>,
}

impl Turns {
    /// Waits for all the calls there are once this is first polled.
    pub async fn finish(self) {
        let last = self.last.borrow_mut().take();
        if let Some(last) = last {
            last.await;
        }
    }
}

/// How a failed call is reported: under its title, and as a toast unless it's quiet when the call
/// fails.
pub struct Failure {
    title: SharedString,
    /// Whether it's held for the badge without a toast, asked when the call fails. None for one
    /// that always toasts.
    quiet: Option<Box<dyn FnOnce() -> bool>>,
    /// Whether a quiet one takes the place of the last failure with its title.
    replaces: bool,
}

impl Failure {
    /// A failure a control may show. It's held for the badge without a toast if a claim on `key`
    /// is held when the call fails, and toasts otherwise.
    pub fn unless_claimed<K: Eq + Hash + Clone + 'static>(
        title: impl Into<SharedString>,
        claims: &Claims<K>,
        key: K,
    ) -> Self {
        let claims = claims.clone();
        Self {
            title: title.into(),
            quiet: Some(Box::new(move || claims.claimed(&key))),
            replaces: false,
        }
    }

    /// A failure of work the user didn't ask for, such as a fetch in the background. It's held
    /// for the badge without a toast, in place of the last one with its title.
    pub fn quiet(title: impl Into<SharedString>) -> Self {
        Self::quiet_if(title, || true)
    }

    /// A failure that's [`Self::quiet`] if `quiet` says so when the call fails, and toasts
    /// otherwise.
    pub fn quiet_if(
        title: impl Into<SharedString>,
        quiet: impl FnOnce() -> bool + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            quiet: Some(Box::new(quiet)),
            replaces: true,
        }
    }
}

impl From<&'static str> for Failure {
    fn from(title: &'static str) -> Self {
        SharedString::from(title).into()
    }
}

impl From<String> for Failure {
    fn from(title: String) -> Self {
        SharedString::from(title).into()
    }
}

impl From<SharedString> for Failure {
    fn from(title: SharedString) -> Self {
        Self {
            title,
            quiet: None,
            replaces: false,
        }
    }
}
