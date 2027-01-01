//! How a model reaches an I/O backend: each call runs off the UI thread, and a failure is reported
//! to the notices before the model sees it.

use std::{fmt::Debug, hash::Hash, sync::Arc};

use anyhow::{Error, Result};
use gpui::{App, SharedString, Task};

use crate::{Claims, Notice, Notices, Origin, progress::Progress};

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

    /// What the backend knows by itself, so asking it can't block or fail.
    pub fn known<T>(&self, ask: impl FnOnce(&B) -> T) -> T {
        ask(&self.backend)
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
        let running = self.ask(work, cx);
        self.report(failure.into(), running, cx)
    }

    /// Runs `work` on the background executor, for a caller that reports a failure itself.
    pub fn ask<T: Send + 'static>(
        &self,
        work: impl FnOnce(&B) -> Result<T> + Send + 'static,
        cx: &App,
    ) -> Task<Result<T>> {
        let backend = self.backend.clone();
        let executor = cx.background_executor();
        executor.spawn(async move { work(&backend) })
    }

    /// Runs `work` on the background executor as the app quits. By then no notice can show, so a
    /// failure is dropped.
    pub fn last_call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&B) -> Result<T> + Send + 'static,
        cx: &App,
    ) -> Task<()> {
        let backend = self.backend.clone();
        cx.background_executor().spawn(async move {
            work(&backend).ok();
        })
    }

    /// Runs `work` on the background executor. When `work` fails, the task gives `None` and the person
    /// sees no notice, so only use this for something nobody has to know is missing, such as a profile
    /// picture.
    pub fn try_call<T: Send + 'static>(
        &self,
        work: impl FnOnce(&B) -> Result<T> + Send + 'static,
        cx: &App,
    ) -> Task<Option<T>> {
        let backend = self.backend.clone();
        let executor = cx.background_executor();
        executor.spawn(async move { work(&backend).ok() })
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
            let claimed = failure.claimed();
            if claimed {
                cx.update(|cx| failure.progress.end(None, cx));
            }
            if let Err(error) = &result
                && !failure.is_known(error)
            {
                let notice = Notice::failed(failure.title, origin, error);
                cx.update(|cx| {
                    let notices = Notices::global(cx);
                    match (failure.replaces, claimed) {
                        (true, _) => notices.update(cx, |it, cx| it.replace_shown(notice, cx)),
                        (false, true) => notices.update(cx, |it, cx| it.report_shown(notice, cx)),
                        (false, false) => failure.progress.end(Some(notice), cx),
                    }
                });
            }
            result
        })
    }
}

type IsKnown = Box<dyn Fn(&Error) -> bool>;

/// How a failed call is reported: under its title, and as a toast unless a control on screen
/// claims it when the call fails.
pub struct Failure {
    title: SharedString,
    /// Whether a control claims it, asked when the call fails. None for a failure no control
    /// shows.
    claimed: Option<Box<dyn Fn() -> bool>>,
    /// Whether it takes the place of the last failure with its title.
    replaces: bool,
    /// Whether the person was told of an error before, asked when the call fails.
    known: Option<IsKnown>,
    /// What says that the work is under way, which a toast of the failure takes the place of.
    progress: Progress,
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
            claimed: Some(Box::new(move || claims.claimed(&key))),
            replaces: false,
            known: None,
            progress: Progress::default(),
        }
    }

    /// A failure of work the user didn't ask for, such as a fetch in the background. It's held
    /// for the badge without a toast, in place of the last one with its title.
    pub fn quiet(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            claimed: None,
            replaces: true,
            known: None,
            progress: Progress::default(),
        }
    }

    /// Reports nothing when the error is `known`, such as when the last try failed like that too. The
    /// person may have dismissed that one.
    pub fn unless_known(self, known: impl Fn(&Error) -> bool + 'static) -> Self {
        Self {
            known: Some(Box::new(known)),
            ..self
        }
    }

    pub(crate) fn in_place_of(self, progress: Progress) -> Self {
        Self { progress, ..self }
    }

    fn is_known(&self, error: &Error) -> bool {
        self.known.as_ref().is_some_and(|known| known(error))
    }

    fn claimed(&self) -> bool {
        self.claimed.as_ref().is_some_and(|claimed| claimed())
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
            claimed: None,
            replaces: false,
            known: None,
            progress: Progress::default(),
        }
    }
}
