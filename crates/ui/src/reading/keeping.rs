//! Keeps the comments that weren't sent and what's been read from one opening of the page to the
//! next, and puts them back.

use std::{collections::HashMap, path::PathBuf, time::Duration};

use anyhow::Result;
use gpui::{App, AsyncApp, Context, Entity, Subscription, Task};
use model::{LinesStamp, Projects, SavedComment, SavedFile, SavedPlace, SavedReview, Source};

use super::{ReadFile, ReadingView, comments::Comment, loading::Loading, page_file::PageFile};

/// How long after the page is drawn it's kept, so typing doesn't write it at every key.
const KEEP_AFTER: Duration = Duration::from_secs(1);

/// Where the review is kept, and what's there from this page.
pub(super) struct Keeper {
    projects: Entity<Projects>,
    worktree: PathBuf,
    source: Source,
    /// Every comment the page kept or was given, so any others there are another window's. None
    /// until those are back on the page, as keeping it before then would lose them.
    was: Option<Vec<SavedComment>>,
    /// The review as it's kept.
    last: SavedReview,
    /// Whether the page kept it since it opened, which counts as using it.
    used: bool,
    /// Whether the user knows that comments can't be kept, until they can again.
    told: bool,
    waiting: Option<Task<()>>,
    _closed: Subscription,
}

/// A review kept before, for the files there are now.
pub(super) struct Kept {
    review: SavedReview,
    /// Those of its files with read lines that still have the texts they had, by their path now,
    /// with the lines they were compared at.
    same: HashMap<PathBuf, (SavedFile, LinesStamp)>,
}

impl ReadingView {
    /// Has `projects` keep the page's review with those of `worktree`, unless it's of a pull
    /// request.
    pub fn kept_in(
        mut self,
        projects: Entity<Projects>,
        worktree: PathBuf,
        cx: &mut Context<Self>,
    ) -> Self {
        self.keeper = self.source().map(|source| Keeper {
            projects,
            worktree,
            source,
            was: None,
            last: SavedReview::default(),
            used: false,
            told: false,
            waiting: None,
            _closed: cx.on_release(|this, cx| {
                if let Some((_, keeping)) = this.keep(cx) {
                    keeping.detach();
                }
            }),
        });
        self
    }

    /// How many comments closing the page would lose, as they aren't sent or kept.
    pub fn unkept(&self, cx: &App) -> usize {
        let last = self.keeper.as_ref().map(|it| &it.last);
        let is_kept = |comment| last.is_some_and(|last| last.comments.contains(comment));
        let comments = self.review(cx).comments;
        comments.iter().filter(|comment| !is_kept(comment)).count()
    }

    /// Reads what was kept, until the files show.
    pub(super) fn read_kept(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<Option<SavedReview>>>> {
        let shows = matches!(self.loading, Loading::Done { .. });
        let keeper = self.keeper.as_ref().filter(|_| !shows)?;
        let (worktree, source) = (keeper.worktree.clone(), keeper.source.clone());
        let read = |projects: &mut Projects, cx: &mut Context<_>| {
            projects.kept_review(worktree, source, cx)
        };
        Some(keeper.projects.update(cx, read))
    }

    /// Shows `files` as [`Self::set_files`] does, but as if the page had been open since the
    /// `kept` review, so its comments go where their lines went.
    pub(super) fn go_on_from(&mut self, kept: Kept, files: Vec<ReadFile>, cx: &mut Context<Self>) {
        let Kept { review, same } = kept;
        let mut texts: HashMap<_, _> = (review.files.into_iter())
            .map(|file| (file.path, file.texts))
            .collect();
        let mut paths: Vec<_> = review.comments.iter().map(|it| it.path.clone()).collect();
        paths.sort();
        paths.dedup();
        self.files = (paths.iter())
            .map(|path| PageFile::kept(path.clone(), texts.remove(path).flatten()))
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
        // Where its comments are now, as they'd get there again from what's kept.
        let last = self.review(cx);
        if let Some(keeper) = &mut self.keeper {
            keeper.was = Some(review.comments);
            keeper.last = last;
        }
    }

    /// Keeps the page in a moment, unless that's about to happen already.
    pub(super) fn keep_soon(&mut self, cx: &mut Context<Self>) {
        let Some(keeper) = &mut self.keeper else {
            return;
        };
        if keeper.was.is_some() && keeper.waiting.is_none() {
            keeper.waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(KEEP_AFTER).await;
                this.update(cx, |this, cx| {
                    if let Some(keeper) = &mut this.keeper {
                        keeper.waiting = None;
                    }
                    this.keep_now(cx).detach();
                })
                .ok();
            }));
        }
    }

    /// Keeps the page as it is now. What still isn't once that's done, [`Self::unkept`] counts.
    pub fn keep_now(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let Some((review, keeping)) = self.keep(cx) else {
            return Task::ready(());
        };
        cx.spawn(async move |this, cx| {
            let kept = keeping.await.is_ok();
            this.update(cx, |this, _| {
                if let Some(keeper) = &mut this.keeper {
                    keeper.told = !kept && (keeper.told || !review.comments.is_empty());
                    if kept {
                        keeper.last = review;
                        keeper.used = true;
                    }
                }
            })
            .ok();
        })
    }

    /// Starts to keep the review as it is now, if it changed since it last was.
    fn keep(&mut self, cx: &mut App) -> Option<(SavedReview, Task<Result<()>>)> {
        let review = self.review(cx);
        let keeper = self.keeper.as_mut()?;
        let was = keeper.was.as_mut()?;
        if keeper.used && keeper.last == review {
            return None;
        }
        for comment in &review.comments {
            if !was.contains(comment) {
                was.push(comment.clone());
            }
        }
        let (worktree, source) = (keeper.worktree.clone(), keeper.source.clone());
        let quiet = keeper.told || review.comments.is_empty();
        let (written, was) = (review.clone(), was.clone());
        let keeping = keeper.projects.update(cx, |projects, cx| {
            projects.keep_review(worktree, source, written, was, quiet, cx)
        });
        Some((review, keeping))
    }

    /// The comments that weren't sent, with the one being written, and what's been read.
    fn review(&self, cx: &App) -> SavedReview {
        let mut comments: Vec<_> = self.comments.unsent().map(Comment::to_keep).collect();
        comments.extend(self.draft_to_keep(cx));
        let files = self.files.iter().filter_map(|file| {
            let path = &file.file.change.path;
            let on_lines = |it: &SavedComment| {
                matches!(it.place, SavedPlace::Lines { .. }) && it.path == *path
            };
            file.to_keep(comments.iter().any(on_lines))
        });
        SavedReview {
            files: files.collect(),
            comments,
        }
    }
}

impl Kept {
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
