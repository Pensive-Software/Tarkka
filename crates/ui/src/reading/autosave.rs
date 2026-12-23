//! Saves the comments that weren't sent and what's been read, and puts them back when the page is
//! opened again.

use std::{collections::HashMap, path::PathBuf, time::Duration};

use anyhow::Result;
use gpui::{App, AsyncApp, Context, Entity, Subscription, Task};
use model::{LinesStamp, Projects, SavedComment, SavedFile, SavedPlace, SavedReview, Source};

use super::{ReadFile, ReadingView, comments::Comment, loading::Loading, page_file::PageFile};

/// How long after the page is drawn it's saved, so typing doesn't write it at every key.
const SAVE_AFTER: Duration = Duration::from_secs(1);

/// Where the review is saved, and what's there from this page.
pub(super) struct Autosave {
    projects: Entity<Projects>,
    worktree: PathBuf,
    source: Source,
    /// None until what was saved is back on the page, as saving it before then would lose that.
    baseline: Option<Baseline>,
    waiting: Option<Task<()>>,
    _closed: Subscription,
}

/// What the page knows of the saved review.
struct Baseline {
    /// The page as it was last saved, or as it opened.
    saved: SavedReview,
    /// Every comment the page saved or was given. Any others there are another window's.
    known_comments: Vec<SavedComment>,
}

/// A saved review, compared with the files there are now.
pub(super) struct SavedPage {
    review: SavedReview,
    /// Those of its files with read lines that still have the texts they had, by their path now,
    /// with the lines they were compared at.
    same: HashMap<PathBuf, (SavedFile, LinesStamp)>,
}

impl ReadingView {
    /// Has `projects` save the page's review with those of `worktree`, unless it's of a pull
    /// request.
    pub fn saved_in(
        mut self,
        projects: Entity<Projects>,
        worktree: PathBuf,
        cx: &mut Context<Self>,
    ) -> Self {
        self.autosave = self.source().map(|source| Autosave {
            projects,
            worktree,
            source,
            baseline: None,
            waiting: None,
            _closed: cx.on_release(|this, cx| {
                if let Some((_, saving)) = this.start_saving(cx) {
                    saving.detach();
                }
            }),
        });
        self
    }

    /// How many comments closing the page would lose, as they aren't sent or saved.
    pub fn unsaved_comments(&self, cx: &App) -> usize {
        let baseline = self.autosave.as_ref().and_then(|it| it.baseline.as_ref());
        let is_saved = |comment| baseline.is_some_and(|it| it.saved.comments.contains(comment));
        let comments = self.review(cx).comments;
        comments.iter().filter(|comment| !is_saved(comment)).count()
    }

    /// Reads what was saved, until the files show.
    pub(super) fn read_saved(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<Option<SavedReview>>>> {
        let shows = matches!(self.loading, Loading::Done { .. });
        let autosave = self.autosave.as_ref().filter(|_| !shows)?;
        let (worktree, source) = (autosave.worktree.clone(), autosave.source.clone());
        let read = |projects: &mut Projects, cx: &mut Context<_>| {
            projects.saved_review(worktree, source, cx)
        };
        Some(autosave.projects.update(cx, read))
    }

    /// Shows `files` as [`Self::set_files`] does, but as if the page had been open since the
    /// `saved` review, so its comments go where their lines went.
    pub(super) fn restore(
        &mut self,
        saved: SavedPage,
        files: Vec<ReadFile>,
        cx: &mut Context<Self>,
    ) {
        let SavedPage { review, same } = saved;
        let mut texts: HashMap<_, _> = (review.files.into_iter())
            .map(|file| (file.path, file.texts))
            .collect();
        let mut paths: Vec<_> = review.comments.iter().map(|it| it.path.clone()).collect();
        paths.sort();
        paths.dedup();
        self.files = (paths.iter())
            .map(|path| PageFile::saved(path.clone(), texts.remove(path).flatten()))
            .collect();
        self.list.set_files(&paths);
        for comment in &review.comments {
            let file = paths.binary_search(&comment.path);
            self.comments
                .put_back(file.expect("each has its file"), comment);
        }
        self.set_files(files, cx);
        for file in &mut self.files {
            if let Some((was, at)) = same.get(&file.file.change.path) {
                file.read_before(was, *at);
            }
        }
        // With its comments where they are now, as they'd get there again from what's saved.
        let saved = self.review(cx);
        if let Some(autosave) = &mut self.autosave {
            autosave.baseline = Some(Baseline {
                saved,
                known_comments: review.comments,
            });
        }
    }

    /// Saves the page in a moment, unless that's about to happen already.
    pub(super) fn save_soon(&mut self, cx: &mut Context<Self>) {
        let Some(autosave) = &mut self.autosave else {
            return;
        };
        if autosave.baseline.is_some() && autosave.waiting.is_none() {
            autosave.waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SAVE_AFTER).await;
                this.update(cx, |this, cx| {
                    if let Some(autosave) = &mut this.autosave {
                        autosave.waiting = None;
                    }
                    this.save_now(cx).detach();
                })
                .ok();
            }));
        }
    }

    /// Saves the page as it is now. What still isn't once that's done,
    /// [`Self::unsaved_comments`] counts.
    pub fn save_now(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let Some((review, saving)) = self.start_saving(cx) else {
            return Task::ready(());
        };
        cx.spawn(async move |this, cx| {
            if saving.await.is_err() {
                return;
            }
            this.update(cx, |this, _| {
                if let Some(baseline) = this.autosave.as_mut().and_then(|it| it.baseline.as_mut()) {
                    baseline.saved = review;
                }
            })
            .ok();
        })
    }

    /// Starts to save the review as it is now, if it changed since it last was.
    fn start_saving(&mut self, cx: &mut App) -> Option<(SavedReview, Task<Result<()>>)> {
        let review = self.review(cx);
        let autosave = self.autosave.as_mut()?;
        let baseline = autosave.baseline.as_mut()?;
        if baseline.saved == review {
            return None;
        }
        let known = &mut baseline.known_comments;
        for comment in &review.comments {
            if !known.contains(comment) {
                known.push(comment.clone());
            }
        }
        let (worktree, source) = (autosave.worktree.clone(), autosave.source.clone());
        let (written, known) = (review.clone(), known.clone());
        let saving = autosave.projects.update(cx, |projects, cx| {
            projects.save_review(worktree, source, written, known, cx)
        });
        Some((review, saving))
    }

    /// The comments that weren't sent, with the one being written, and what's been read.
    fn review(&self, cx: &App) -> SavedReview {
        let mut comments: Vec<_> = self.comments.unsent().map(Comment::to_save).collect();
        comments.extend(self.draft_to_save(cx));
        let files = self.files.iter().filter_map(|file| {
            let path = &file.file.change.path;
            let on_lines = |it: &SavedComment| {
                matches!(it.place, SavedPlace::Lines { .. }) && it.path == *path
            };
            file.to_save(comments.iter().any(on_lines))
        });
        SavedReview {
            files: files.collect(),
            comments,
        }
    }
}

impl SavedPage {
    /// `review`, compared with `files` off the UI thread, as there can be many.
    pub async fn new(review: SavedReview, files: &[ReadFile], cx: &mut AsyncApp) -> Self {
        let read: HashMap<_, _> = (review.files.iter())
            .filter(|file| !file.read.is_empty())
            .map(|file| (&file.path, file))
            .collect();
        let compare: Vec<_> = cx.update(|cx| {
            let compare = files.iter().filter_map(|file| {
                let (path, from) = (&file.change.path, file.change.renamed_from.as_ref());
                let was = read.get(path).or_else(|| read.get(from?))?;
                let document = file.document.as_ref()?.read(cx);
                let at = document.lines_stamp();
                Some((path.clone(), (*was).clone(), document.texts(), at))
            });
            compare.collect()
        });
        let same = cx.background_executor().spawn(async move {
            (compare.into_iter())
                .filter(|(_, was, texts, _)| texts.id() == was.id)
                .map(|(path, was, _, at)| (path, (was, at)))
                .collect()
        });
        Self {
            same: same.await,
            review,
        }
    }
}
