//! The card that shows once the pointer rests on the blame column: which commit the lines there
//! are from.

use std::time::Duration;

use components::{CommitCard, HoverCard, Tone};
use gpui::{AnyElement, App, Context, EventEmitter, SharedString, Task, WeakEntity, prelude::*};
use model::{CommitChanges, Load, short_sha};

use super::{
    Editor,
    hover::{HOVER_DELAY, LEAVE_DELAY},
};
use crate::{age::ago, description::unwrapped};

/// Asks for the page of the commit with that SHA.
pub struct OpenCommit(pub SharedString);

impl EventEmitter<OpenCommit> for Editor {}

pub(super) struct BlameCard {
    /// The row it hangs below.
    row: usize,
    /// The row whose part of the column the pointer is on. `None` once it's on the card.
    over: Option<usize>,
    /// Set once the pointer has rested long enough.
    shown: bool,
    /// Only for its description, since blame has the rest.
    commit: Option<Load<CommitChanges>>,
    _task: Task<()>,
    /// Closes the card unless the pointer reaches it first.
    leaving: Option<Task<()>>,
}

impl Editor {
    /// The pointer went onto `row`'s part of the column, or off it.
    pub(super) fn hover_blame(&mut self, row: usize, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            if !self.selecting {
                self.rest_on_blame(row, HOVER_DELAY, cx);
            }
            return;
        }
        // The row it went to can say so before this one does.
        let Some(card) = (self.blame.card.as_mut()).filter(|card| card.over == Some(row)) else {
            return;
        };
        if !card.shown {
            self.blame.card = None;
            return;
        }
        card.leaving = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LEAVE_DELAY).await;
            this.update(cx, |this, cx| this.close_blame_card(cx)).ok();
        }));
    }

    /// Shows the card after `delay`, unless the pointer leaves first.
    pub(super) fn rest_on_blame(&mut self, row: usize, delay: Duration, cx: &mut Context<Self>) {
        let below = self.blame.card.as_ref().map(|card| card.row);
        let stays = below.is_some_and(|below| self.blame.same_run(below, row));
        if let Some(card) = self.blame.card.as_mut().filter(|card| stays && card.shown) {
            card.over = Some(row);
            card.leaving = None;
            return;
        }
        let Some(beside) = self.blame.beside.get(row).copied().flatten() else {
            self.close_blame_card(cx);
            return;
        };
        let (side, line) = beside.line;
        let document = self.document.as_ref().map(|it| it.read(cx));
        let commit = document.and_then(|it| it.line_commit(side, line));
        let sha = commit.map(|commit| commit.sha.clone());
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let reading = this.update(cx, |this, cx| {
                this.blame.card.as_mut()?.shown = true;
                cx.notify();
                let source = this.blame.source.as_ref()?;
                source.projects.update(cx, |projects, cx| {
                    Some(projects.read_commit(&source.worktree, sha?, cx))
                })
            });
            let Some(reading) = reading.ok().flatten() else {
                return;
            };
            let commit = reading.await;
            this.update(cx, |this, cx| {
                if let Some(card) = &mut this.blame.card {
                    card.commit = Some(commit);
                    cx.notify();
                }
            })
            .ok();
        });
        // Replacing the card drops its task, so an older answer can't land on it.
        self.blame.card = Some(BlameCard {
            row,
            over: Some(row),
            shown: false,
            commit: None,
            _task: task,
            leaving: None,
        });
        cx.notify();
    }

    /// The card stays while the pointer is on it.
    pub(super) fn blame_card_hovered(&mut self, hovered: bool, cx: &mut Context<Self>) {
        if !hovered {
            self.close_blame_card(cx);
        } else if let Some(card) = &mut self.blame.card {
            card.over = None;
            card.leaving = None;
        }
    }

    pub(super) fn close_blame_card(&mut self, cx: &mut Context<Self>) {
        if self.blame.card.take().is_some() {
            cx.notify();
        }
    }

    /// `None` when it doesn't hang below `row`.
    pub(super) fn render_blame_card(
        &self,
        row: usize,
        this: &WeakEntity<Self>,
        cx: &App,
    ) -> Option<AnyElement> {
        let card = (self.blame.card.as_ref()).filter(|card| card.shown && card.row == row)?;
        let (side, line) = self.blame.beside.get(row).copied()??.line;
        let Some(commit) = self.document.as_ref()?.read(cx).line_commit(side, line) else {
            let card = HoverCard::new("blame-card");
            let card = card.problem(Tone::Neutral, "Not committed yet", None);
            return Some(card.into_any_element());
        };
        let description = match &card.commit {
            Some(Load::Ready(read)) => read.description.as_deref().map(unwrapped),
            Some(Load::Failed(_)) => Some("Couldn't read its description".into()),
            Some(Load::Loading) | None => None,
        };
        let now = self.blame.source.as_ref()?.projects.read(cx).now();
        let login = commit.login().map(|login| login.to_owned().into());
        let (this, sha) = (this.clone(), commit.sha.clone());
        let card = CommitCard::new(short_sha(&sha).to_owned(), commit.title.clone())
            .written(commit.author.clone(), login, ago(now, commit.written))
            .description(description.map(Into::into))
            .on_open(move |_, cx| {
                this.update(cx, |this, cx| {
                    this.close_blame_card(cx);
                    cx.emit(OpenCommit(sha.clone()));
                })
                .ok();
            });
        Some(card.into_any_element())
    }
}
