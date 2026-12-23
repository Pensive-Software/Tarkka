//! How `Projects` keeps reviews between openings: one read or write at a time, off the UI thread.

use std::{cell::Cell, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

use anyhow::{Context as _, Result};
use gpui::{Context, Subscription, Task};

use super::Projects;
use crate::{
    Backend, Failure, Origin, ReviewBackend, SavedComment, SavedReview, Source, backend::Turns,
    clock,
};

/// How long a review with no comments is kept without being opened.
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub(super) struct Reviews {
    backend: Backend<dyn ReviewBackend>,
    /// The calls, so a read has all that was written before it.
    turns: Turns,
    /// Whether a toast said that comments can't be saved, until they can again.
    told: Rc<Cell<bool>>,
    /// Has the app wait for the calls before it quits.
    _quit: Subscription,
}

impl Projects {
    /// Keeps reviews in `backend` from now on, once it has forgotten the old ones.
    pub fn keep_reviews(&mut self, backend: Arc<dyn ReviewBackend>, cx: &mut Context<Self>) {
        let turns = Turns::default();
        self.reviews = Some(Reviews {
            backend: Backend::new(backend, Origin::Config),
            turns: turns.clone(),
            told: Rc::default(),
            _quit: cx.on_app_quit(move |_, _| turns.clone().finish()),
        });
        let then = clock::now() - KEPT_FOR;
        let forget = move |backend: &(dyn ReviewBackend + 'static)| backend.forget_read(then);
        self.call_reviews(Failure::quiet("Couldn't forget old reviews"), forget, cx)
            .detach();
    }

    /// The review kept of what `source` changes in `worktree`, if there's one, which is then kept
    /// for as long again.
    pub fn kept_review(
        &mut self,
        worktree: PathBuf,
        source: Source,
        cx: &mut Context<Self>,
    ) -> Task<Result<Option<SavedReview>>> {
        let now = clock::now();
        self.call_reviews(
            "Couldn't read your saved comments".into(),
            move |backend| {
                let read = backend.read(&worktree, &source);
                let read = read.context("New ones won't be saved either")?;
                if let Some(review) = &read {
                    // Nothing on the page is lost when this fails, so it isn't reported.
                    backend.write(&worktree, &source, review, now).ok();
                }
                Ok(read)
            },
            cx,
        )
    }

    /// Keeps `review` of what `source` changes in `worktree`, in place of the one there. `was` has
    /// every comment the caller kept or was given, so any others there are another window's, which
    /// stay. The first failure that leaves a comment unsaved toasts, and no other until this works
    /// again.
    pub fn keep_review(
        &mut self,
        worktree: PathBuf,
        source: Source,
        mut review: SavedReview,
        was: Vec<SavedComment>,
        cx: &mut Context<Self>,
    ) -> Task<Result<()>> {
        let Some(reviews) = &self.reviews else {
            return Task::ready(Ok(()));
        };
        let now = clock::now();
        let has_comments = !review.comments.is_empty();
        let (told, tell) = (reviews.told.clone(), reviews.told.clone());
        let failure = Failure::quiet_if("Couldn't save your comments", move || {
            !has_comments || tell.replace(true)
        });
        let keeping = self.call_reviews(
            failure,
            move |backend| {
                if let Some(kept) = backend.read(&worktree, &source)? {
                    review.take_others(kept, &was);
                }
                backend.write(&worktree, &source, &review, now)
            },
            cx,
        );
        cx.spawn(async move |_, _| {
            keeping.await?;
            told.set(false);
            Ok(())
        })
    }

    /// Runs `call` once the calls before it are done. Resolves to its default without a backend.
    fn call_reviews<T: Default + Send + 'static>(
        &mut self,
        failure: Failure,
        call: impl FnOnce(&(dyn ReviewBackend + 'static)) -> Result<T> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<Result<T>> {
        match &self.reviews {
            Some(reviews) => (reviews.backend).call_in_turn(failure, &reviews.turns, call, cx),
            None => Task::ready(Ok(T::default())),
        }
    }
}

#[cfg(test)]
mod tests;
