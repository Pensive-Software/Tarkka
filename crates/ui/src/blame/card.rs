//! The card that shows once the pointer rests on the blame column: which commit the lines there
//! are from.

use std::{path::PathBuf, time::Duration};

use components::{CommitCard, HoverCard, Tone};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, SharedString, Task, Window, prelude::*,
    relative,
};
use model::{LineCommit, Load, Projects, short_sha};
use theme::dp;

use super::login;
use crate::{
    age::ago,
    description::unwrapped,
    editor::{LEAVE_DELAY, hang},
    view_callback,
};

/// Asks for the page of the commit with that SHA.
#[derive(Clone)]
pub struct OpenCommit(pub SharedString);

/// A file by its place in the view, and one of its runs of lines from one commit.
pub(crate) type Run = (usize, usize);

/// The view that has the column draws it with [`hang_card`].
pub(crate) struct BlameCard {
    projects: Entity<Projects>,
    worktree: PathBuf,
    resting: Option<Resting>,
}

struct Resting {
    /// The row the pointer came to first.
    row: usize,
    run: Run,
    /// The row whose part of the column the pointer is on. `None` once it's on the card.
    over: Option<usize>,
    /// Set once the pointer has rested long enough.
    shown: bool,
    /// `None` for lines that aren't committed.
    commit: Option<LineCommit>,
    description: Option<SharedString>,
    _task: Task<()>,
    /// Closes the card unless the pointer reaches it first.
    leaving: Option<Task<()>>,
}

impl EventEmitter<OpenCommit> for BlameCard {}

impl BlameCard {
    pub fn new(projects: Entity<Projects>, worktree: PathBuf) -> Self {
        Self {
            projects,
            worktree,
            resting: None,
        }
    }

    /// The pointer went onto `row`'s part of the column, whose line is from `commit`. Shows the
    /// card after `delay`, unless the pointer leaves first. One that shows stays while the pointer
    /// is on the same run.
    pub fn rest_on(
        &mut self,
        row: usize,
        run: Run,
        commit: Option<LineCommit>,
        delay: Duration,
        cx: &mut Context<Self>,
    ) {
        if let Some(resting) = (self.resting.as_mut()).filter(|it| it.shown && it.run == run) {
            resting.over = Some(row);
            resting.leaving = None;
            return;
        }
        let sha = commit.as_ref().map(|commit| commit.sha.clone());
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let reading = this.update(cx, |this, cx| {
                this.resting.as_mut()?.shown = true;
                cx.notify();
                let (projects, sha) = (this.projects.clone(), sha?);
                Some(projects.update(cx, |projects, cx| {
                    projects.read_commit(&this.worktree, sha, cx)
                }))
            });
            let Some(reading) = reading.ok().flatten() else {
                return;
            };
            let description = match reading.await {
                Load::Ready(read) => read.description.as_deref().map(unwrapped),
                Load::Failed(_) => Some("Couldn't read its description".into()),
                Load::Loading => None,
            };
            this.update(cx, |this, cx| {
                if let Some(resting) = &mut this.resting {
                    resting.description = description.map(Into::into);
                    cx.notify();
                }
            })
            .ok();
        });
        // Replacing it drops its task, so an older answer can't land on it.
        self.resting = Some(Resting {
            row,
            run,
            over: Some(row),
            shown: false,
            commit,
            description: None,
            _task: task,
            leaving: None,
        });
        cx.notify();
    }

    /// The pointer went off `row`'s part of the column.
    pub fn leave(&mut self, row: usize, cx: &mut Context<Self>) {
        // The row it went to can say so before this one does.
        let Some(resting) = (self.resting.as_mut()).filter(|it| it.over == Some(row)) else {
            return;
        };
        if !resting.shown {
            self.resting = None;
            return;
        }
        resting.leaving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVE_DELAY).await;
            this.update(cx, |this, cx| this.close(cx)).ok();
        }));
    }

    /// It stays while the pointer is on it.
    fn hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if !hovered {
            self.close(cx);
        } else if let Some(resting) = &mut self.resting {
            resting.over = None;
            resting.leaving = None;
        }
    }

    /// Whether the lines it's about, or waits on, are in `file`.
    pub fn is_in(&self, file: usize) -> bool {
        self.resting.as_ref().is_some_and(|it| it.run.0 == file)
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.resting.take().is_some() {
            cx.notify();
        }
    }
}

/// `element`, which draws `row`, with the card below it if that's where it shows.
pub(crate) fn hang_card(
    element: AnyElement,
    card: &Entity<BlameCard>,
    row: usize,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let resting = card.read(cx).resting.as_ref();
    if !resting.is_some_and(|it| it.shown && it.row == row) {
        return element;
    }
    let at = (dp(8.).to_pixels(window.rem_size()), relative(1.).into());
    let hovered = card.downgrade();
    let on_hover = move |on: bool, cx: &mut App| {
        hovered.update(cx, |card, cx| card.hovered(on, cx)).ok();
    };
    hang(element, card.clone(), at, on_hover, window)
}

impl Render for BlameCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(resting) = &self.resting else {
            return gpui::Empty.into_any_element();
        };
        let Some(commit) = &resting.commit else {
            let card = HoverCard::new("blame-card");
            let card = card.problem(Tone::Neutral, "Not committed yet", None);
            return card.into_any_element();
        };
        let now = self.projects.read(cx).now();
        let sha = commit.sha.clone();
        CommitCard::new(short_sha(&sha).to_owned(), commit.title.clone())
            .written(
                commit.author.clone(),
                login(commit),
                ago(now, commit.written),
            )
            .description(resting.description.clone())
            .on_open(view_callback(cx, move |this: &mut Self, _, cx| {
                this.close(cx);
                cx.emit(OpenCommit(sha.clone()));
            }))
            .into_any_element()
    }
}
