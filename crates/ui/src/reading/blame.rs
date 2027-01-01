//! The column beside the page's lines that says who last changed each, and when.

use std::{collections::HashMap, mem, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use components::{BlameMark, IconButton};
use gpui::{App, Context, Entity, Pixels, Subscription, Task, WeakEntity, prelude::*};
use model::{DiffLine, Document};
use settings::{Scope, Settings};
use theme::{Dp, dp};

use super::{ReadingEvent, ReadingView, lines::Body, page_file::PageFile};
use crate::{
    blame::{
        Beside, BlameCard, KnownBlame, OpenBlamed, beside, blame_button, blame_failed, shows_blame,
    },
    editor::{HOVER_DELAY, Mode},
    view_callback_with,
};

/// How long the page rests before the files on screen are read.
const REST: Duration = Duration::from_millis(150);

pub(super) struct PageBlame {
    worktree: PathBuf,
    pub scope: Scope,
    pub card: Entity<BlameCard>,
    /// How far the page was scrolled when it last drew the column. `None` while the setting is off.
    at: Option<Pixels>,
    /// Set from when the page moves until it has rested.
    pub moving: Option<Task<()>>,
    /// The rows moved, so the card can't stay below its own.
    pub moved: bool,
    _following: [Subscription; 3],
}

/// What's beside a file's lines.
pub(super) struct FileBlame {
    /// What `beside` was worked out from.
    known: KnownBlame,
    /// Empty until each line's commit is known.
    beside: HashMap<DiffLine, Beside>,
}

impl PageFile {
    /// Returns whether what's beside its lines was worked out again.
    fn follow_blame(&mut self, cx: &App) -> bool {
        let (Some(document), Body::Code(rows)) = (&self.file.document, &self.body) else {
            return false;
        };
        let document = document.read(cx);
        let known = KnownBlame::of(document);
        let same = self.blame.as_ref().is_some_and(|it| it.known == known);
        if same || !document.wants_blame() {
            return false;
        }
        let beside = beside(document, rows, Mode::Changes).into_iter().flatten();
        let beside = beside.map(|it| (it.line, it)).collect();
        self.blame = Some(FileBlame { known, beside });
        true
    }
}

impl ReadingView {
    /// Has the column show while its setting is on in `scope`. A page without this never has it.
    pub fn blames(mut self, worktree: PathBuf, scope: Scope, cx: &mut Context<Self>) -> Self {
        let projects = self.projects.clone();
        let card = cx.new(|_| BlameCard::new(projects, worktree.clone(), self.number()));
        let settings = cx.observe_global::<Settings>(|_, cx| cx.notify());
        let shown = cx.observe(&card, |_, _, cx| cx.notify());
        let open = cx.subscribe(&card, |_, _, open: &OpenBlamed, cx| {
            cx.emit(ReadingEvent::OpenBlamed(open.clone()))
        });
        self.blame = Some(PageBlame {
            worktree,
            scope,
            card,
            at: None,
            moving: None,
            moved: false,
            _following: [settings, shown, open],
        });
        self
    }

    pub(super) fn shows_blame(&self, cx: &App) -> bool {
        let blame = self.blame.as_ref();
        blame.is_some_and(|blame| shows_blame(blame.scope, cx))
    }

    /// How much room the column takes from the lines.
    pub(super) fn blame_width(&self, cx: &App) -> Dp {
        match self.shows_blame(cx) {
            true => BlameMark::WIDTH,
            false => dp(0.),
        }
    }

    /// Reads blame of `files`, the ones on screen, and finds what's beside their lines. The ones the
    /// page only passes aren't read, since each can take Git a while.
    pub(super) fn follow_blame(&mut self, files: Range<usize>, cx: &mut Context<Self>) {
        let on = self.shows_blame(cx);
        let at = self.scroll_top();
        let Some(blame) = &mut self.blame else {
            return;
        };
        if !on {
            (blame.at, blame.moving) = (None, None);
            return blame.card.update(cx, |card, cx| card.close(cx));
        }
        let before = blame.at.replace(at);
        if before.is_some_and(|before| before != at) {
            blame.moving = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REST).await;
                this.update(cx, |this, cx| {
                    if let Some(blame) = &mut this.blame {
                        blame.moving = None;
                        cx.notify();
                    }
                })
                .ok();
            }));
        }
        if blame.moving.is_none() {
            let turned_on = before.is_none();
            let documents = self.files[files.clone()].iter();
            for document in documents.filter_map(|file| file.file.document.as_ref()) {
                // Turning it on again tries again what couldn't be read.
                if turned_on || !document.read(cx).wants_blame() {
                    self.projects.update(cx, |projects, cx| {
                        projects.read_blame(&blame.worktree, document, cx)
                    });
                }
            }
        }
        let mut moved = mem::take(&mut blame.moved);
        for file in files {
            if self.files[file].follow_blame(cx) {
                moved |= blame.card.read(cx).is_in(file);
            }
        }
        if moved {
            blame.card.update(cx, |card, cx| card.close(cx));
        }
    }

    /// `None` while the column doesn't show.
    pub(super) fn blame_mark(&self, row: usize, cx: &Context<Self>) -> Option<BlameMark> {
        if !self.shows_blame(cx) {
            return None;
        }
        let Some((beside, document)) = self.beside(row) else {
            return Some(BlameMark::default());
        };
        let layout = self.lines.layout;
        let on_hover = view_callback_with(cx, move |this: &mut Self, hovered, _, cx| {
            if this.lines.layout == layout {
                this.hover_blame(row, hovered, cx)
            }
        });
        let mark = beside.mark(document.read(cx), self.projects.read(cx));
        Some(mark.on_hover(("blame", row), Rc::new(on_hover)))
    }

    pub(super) fn beside(&self, row: usize) -> Option<(Beside, &Entity<Document>)> {
        let row = &self.lines.rows[row];
        let PageFile { file, blame, .. } = &self.files[row.file];
        let beside = blame.as_ref()?.beside.get(&row.line()?)?;
        Some((*beside, file.document.as_ref()?))
    }

    /// The pointer went onto `row`'s part of the column, or off it.
    fn hover_blame(&mut self, row: usize, hovered: bool, cx: &mut Context<Self>) {
        match &self.blame {
            Some(blame) if !hovered => blame.card.update(cx, |card, cx| card.leave(row, cx)),
            _ if self.drag.is_some() || self.line_menu.key().is_some() => {}
            _ => self.rest_on_blame(row, HOVER_DELAY, cx),
        }
    }

    pub(super) fn rest_on_blame(&mut self, row: usize, delay: Duration, cx: &mut Context<Self>) {
        let (Some(blame), Some((beside, document))) = (&self.blame, self.beside(row)) else {
            return;
        };
        let commit = document.read(cx).line_commit(beside.line).cloned();
        let run = (self.lines.rows[row].file, beside.run);
        blame
            .card
            .update(cx, |card, cx| card.rest_on(row, run, commit, delay, cx));
    }

    pub(super) fn close_blame_card(&self, cx: &mut Context<Self>) {
        if let Some(blame) = &self.blame {
            blame.card.update(cx, |card, cx| card.close(cx));
        }
    }

    /// `None` for a page that never has the column, or with no files to have it.
    pub(super) fn blame_button(&self, cx: &App) -> Option<IconButton> {
        let blame = self.blame.as_ref().filter(|_| !self.files.is_empty())?;
        let mut shown = self.colored.iter().filter_map(WeakEntity::upgrade);
        let failed = shown.any(|document| blame_failed(document.read(cx)));
        Some(blame_button(blame.scope, failed, cx))
    }
}

#[cfg(test)]
mod tests;
