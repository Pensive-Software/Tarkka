//! A `ReviewBackend` that saves the reviews in memory instead of in files.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

use anyhow::{Result, bail};

use crate::{ReviewBackend, SavedReview, Source};

#[derive(Debug, Default)]
pub struct FakeReviews {
    reviews: Mutex<HashMap<(PathBuf, Source), (SystemTime, SavedReview)>>,
    failing: AtomicBool,
}

impl FakeReviews {
    /// Has reads and writes fail from now on, or work again.
    pub fn fail(&self, fails: bool) {
        self.failing.store(fails, Ordering::Relaxed);
    }

    fn check(&self) -> Result<()> {
        match self.failing.load(Ordering::Relaxed) {
            true => bail!("the disk is full"),
            false => Ok(()),
        }
    }
}

impl ReviewBackend for FakeReviews {
    fn read(&self, worktree: &Path, source: &Source) -> Result<Option<SavedReview>> {
        self.check()?;
        let reviews = self.reviews.lock().unwrap();
        let saved = reviews.get(&(worktree.to_path_buf(), source.clone()));
        Ok(saved.map(|(_, review)| review.clone()))
    }

    fn write(
        &self,
        worktree: &Path,
        source: &Source,
        review: &SavedReview,
        now: SystemTime,
    ) -> Result<()> {
        self.check()?;
        let mut reviews = self.reviews.lock().unwrap();
        let of = (worktree.to_path_buf(), source.clone());
        match review.is_empty() {
            true => reviews.remove(&of),
            false => reviews.insert(of, (now, review.clone())),
        };
        Ok(())
    }

    fn forget_read(&self, then: SystemTime) -> Result<()> {
        let mut reviews = self.reviews.lock().unwrap();
        reviews.retain(|_, (written, review)| *written >= then || !review.comments.is_empty());
        Ok(())
    }
}

#[cfg(test)]
mod tests;
