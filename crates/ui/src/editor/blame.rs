//! The editor's blame column: when blame is read, what's beside each row, and when its card opens.

use std::{path::PathBuf, rc::Rc, time::Duration};

use components::BlameMark;
use gpui::{App, Context, Entity, EventEmitter, Subscription, WeakEntity, Window, prelude::*};
use model::Projects;
use settings::Settings;

use super::{Editor, hover::HOVER_DELAY};
use crate::blame::{Beside, BlameCard, KnownBlame, OpenBlamed, beside, blame_failed, shows_blame};

#[derive(Default)]
pub(super) struct BlameColumn {
    pub source: Option<Source>,
    /// Whether its setting was on when the editor last looked whether to read blame.
    on: bool,
    shows: bool,
    /// What `beside` was worked out from.
    known: KnownBlame,
    /// What's beside each row. Empty until each line's commit is known.
    pub beside: Vec<Option<Beside>>,
}

/// Where blame is read.
pub(super) struct Source {
    projects: Entity<Projects>,
    worktree: PathBuf,
    pub card: Entity<BlameCard>,
    _following: [Subscription; 3],
}

impl EventEmitter<OpenBlamed> for Editor {}

impl Editor {
    /// Has the column show while its setting is on. An editor without this never has it.
    pub fn blames(
        mut self,
        projects: Entity<Projects>,
        worktree: PathBuf,
        cx: &mut Context<Self>,
    ) -> Self {
        let card = cx.new(|_| BlameCard::new(projects.clone(), worktree.clone(), None));
        let settings = cx.observe_global::<Settings>(|this, cx| {
            if shows_blame(this.scope, cx) != this.blame.on {
                this.read_blame(cx);
                cx.notify();
            }
        });
        let shown = cx.observe(&card, |_, _, cx| cx.notify());
        let open = cx.subscribe(&card, |_, _, open: &OpenBlamed, cx| cx.emit(open.clone()));
        self.blame.source = Some(Source {
            projects,
            worktree,
            card,
            _following: [settings, shown, open],
        });
        self
    }

    pub(super) fn read_blame(&mut self, cx: &mut Context<Self>) {
        self.blame.on = shows_blame(self.scope, cx);
        let (Some(source), Some(document)) = (&self.blame.source, &self.document) else {
            return;
        };
        if self.blame.on {
            source.projects.update(cx, |projects, cx| {
                projects.read_blame(&source.worktree, document, cx)
            });
        }
    }

    /// Whether the document's blame couldn't be read, which leaves the column out.
    pub fn blame_failed(&self, cx: &App) -> bool {
        let document = self.document.as_ref();
        document.is_some_and(|document| blame_failed(document.read(cx)))
    }

    /// A file a language server supplies is in no commit, so it has no blame.
    pub(super) fn can_blame(&self, cx: &App) -> bool {
        let document = self.document.as_ref().map(|document| document.read(cx));
        let supplied = document.is_some_and(|document| document.key().as_supplied().is_some());
        self.blame.source.is_some() && !supplied
    }

    /// The column takes room from the lines, which then wrap elsewhere.
    pub(super) fn follow_blame(&mut self, cx: &mut Context<Self>) {
        let shows = self.can_blame(cx)
            && shows_blame(self.scope, cx)
            && !self.shows_panes()
            && !self.blame_failed(cx);
        if shows != self.blame.shows {
            self.blame.shows = shows;
            self.find_blame(cx);
            if self.wrap.is_some() {
                self.list.remeasure();
            }
        }
    }

    /// Does nothing when blame is still what `beside` was worked out from.
    pub(super) fn update_blame(&mut self, cx: &mut Context<Self>) {
        if self.known_blame(cx) != self.blame.known {
            self.find_blame(cx);
        }
    }

    pub(super) fn find_blame(&mut self, cx: &mut Context<Self>) {
        self.blame.known = self.known_blame(cx);
        self.close_blame_card(cx);
        let document = self.document.as_ref().filter(|_| self.blame.shows);
        self.blame.beside = document.map_or_else(Vec::new, |document| {
            beside(document.read(cx), &self.rows, self.laid_out_as())
        });
    }

    fn known_blame(&self, cx: &App) -> KnownBlame {
        let document = self.document.as_ref();
        document.map_or_else(KnownBlame::default, |it| KnownBlame::of(it.read(cx)))
    }

    /// `None` while the column doesn't show.
    pub(super) fn blame_mark(
        &self,
        row: usize,
        this: &WeakEntity<Self>,
        cx: &App,
    ) -> Option<BlameMark> {
        let source = self.blame.source.as_ref().filter(|_| self.blame.shows)?;
        let beside = self.blame.beside.get(row).copied().flatten();
        let Some((beside, document)) = beside.zip(self.document.as_ref()) else {
            return Some(BlameMark::default());
        };
        let this = this.clone();
        let on_hover = move |hovered, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.hover_blame(row, hovered, cx))
                .ok();
        };
        let mark = beside.mark(document.read(cx), source.projects.read(cx));
        Some(mark.on_hover(("blame", row), Rc::new(on_hover)))
    }

    /// The pointer went onto `row`'s part of the column, or off it.
    fn hover_blame(&mut self, row: usize, hovered: bool, cx: &mut Context<Self>) {
        match &self.blame.source {
            Some(source) if !hovered => source.card.update(cx, |card, cx| card.leave(row, cx)),
            _ if self.selecting || self.menu.key().is_some() => {}
            _ => self.rest_on_blame(row, HOVER_DELAY, cx),
        }
    }

    pub(super) fn rest_on_blame(&mut self, row: usize, delay: Duration, cx: &mut Context<Self>) {
        let beside = self.blame.beside.get(row).copied().flatten();
        let (Some(beside), Some(source), Some(document)) =
            (beside, &self.blame.source, &self.document)
        else {
            return;
        };
        let commit = document.read(cx).line_commit(beside.line).cloned();
        (source.card).update(cx, |card, cx| {
            card.rest_on(row, (0, beside.run), commit, delay, cx)
        });
    }

    pub(super) fn close_blame_card(&self, cx: &mut Context<Self>) {
        if let Some(source) = &self.blame.source {
            source.card.update(cx, |card, cx| card.close(cx));
        }
    }
}
