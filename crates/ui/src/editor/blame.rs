//! The column that says who last changed each line and when: its setting, asking for it, and what
//! it has beside each row.

use std::{path::PathBuf, rc::Rc, sync::Arc, time::SystemTime};

use components::{BlameMark, Changed};
use gpui::{App, Context, Entity, Subscription, WeakEntity, Window};
use model::{Blame, Document, DocumentSide, LineCommit, Load, Projects};
use settings::{Control, Scope, Setting, Settings};

use super::{Editor, Mode, Row, blame_card::BlameCard, rows};
use crate::age::{age_or_now, recency};

pub(super) static BLAME: Setting<bool> = Setting {
    key: "editor.blame",
    name: "Blame",
    description: "Shows who last changed each line and how long ago, before the line numbers",
    default: false,
    control: Control::Toggle,
};

pub(crate) fn shows_blame(scope: Scope, cx: &App) -> bool {
    BLAME.get_in(scope, cx)
}

/// Turns it on or off for every file, in `scope`'s own settings if they set it.
pub(crate) fn toggle_blame(scope: Scope, cx: &mut App) {
    let owner = (cx.default_global::<Settings>()).owner(scope, BLAME.key);
    BLAME.set_in(!shows_blame(scope, cx), owner, cx);
}

/// A line of either of the document's texts.
type Place = (DocumentSide, usize);

const SIDES: [DocumentSide; 2] = [DocumentSide::Base, DocumentSide::New];

#[derive(Default)]
pub(super) struct BlameColumn {
    pub source: Option<Source>,
    /// Whether its setting was on when the editor last looked whether to read blame.
    on: bool,
    shows: bool,
    /// What `beside` was worked out from, for each side.
    known: [Option<Arc<Blame>>; 2],
    /// What's beside each row. Empty until each line's commit is known.
    pub beside: Vec<Option<Beside>>,
    pub card: Option<BlameCard>,
}

/// Where blame is read.
pub(super) struct Source {
    pub projects: Entity<Projects>,
    pub worktree: PathBuf,
    _settings: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Beside {
    pub line: Place,
    pub starts: bool,
    pub ends: bool,
    pub banded: bool,
}

impl BlameColumn {
    /// Whether one commit's lines are beside both rows and all between them.
    pub fn same_run(&self, row: usize, other: usize) -> bool {
        let after_first = row.min(other) + 1..row.max(other) + 1;
        let after_first = self.beside.get(after_first);
        after_first.is_some_and(|rows| rows.iter().all(|row| row.is_some_and(|it| !it.starts)))
    }
}

impl Editor {
    /// Has the column show while its setting is on. An editor without this never has it.
    pub fn blames(
        mut self,
        projects: Entity<Projects>,
        worktree: PathBuf,
        cx: &mut Context<Self>,
    ) -> Self {
        self.blame.source = Some(Source {
            projects,
            worktree,
            _settings: cx.observe_global::<Settings>(|this, cx| {
                if shows_blame(this.scope, cx) != this.blame.on {
                    this.read_blame(cx);
                    cx.notify();
                }
            }),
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
        self.document.as_ref().is_some_and(|document| {
            let document = document.read(cx);
            let failed = |side| matches!(document.blame(side), Some(Load::Failed(_)));
            SIDES.into_iter().any(failed)
        })
    }

    /// The column takes room from the lines, which then wrap elsewhere.
    pub(super) fn follow_blame(&mut self, cx: &App) {
        let shows = self.blame.source.is_some()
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
    pub(super) fn update_blame(&mut self, cx: &App) {
        let known = |blame: &Option<Arc<Blame>>| blame.as_ref().map(Arc::as_ptr);
        if self.known_blame(cx).each_ref().map(known) != self.blame.known.each_ref().map(known) {
            self.find_blame(cx);
        }
    }

    pub(super) fn find_blame(&mut self, cx: &App) {
        self.blame.known = self.known_blame(cx);
        self.blame.beside.clear();
        self.blame.card = None;
        let Some(document) = self.document.as_ref().map(|it| it.read(cx)) else {
            return;
        };
        let reading = |side| matches!(document.blame(side), Some(Load::Loading));
        if self.blame.shows && !SIDES.into_iter().any(reading) {
            // Folds hide lines without moving the bands of the ones around them.
            let whole = match self.laid_out_as() {
                Mode::Changes | Mode::File => Mode::File,
                Mode::Plain => Mode::Plain,
            };
            let whole = rows(
                document.diff(),
                document.line_count(),
                whole,
                &[],
                None,
                &[],
            );
            self.blame.beside = beside(document, &self.rows, &whole);
        }
    }

    fn known_blame(&self, cx: &App) -> [Option<Arc<Blame>>; 2] {
        let document = self.document.as_ref().map(|it| it.read(cx));
        SIDES.map(|side| document?.blame(side)?.ready().cloned())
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
        let (side, line) = beside.line;
        let now = source.projects.read(cx).now();
        let commit = document.read(cx).line_commit(side, line);
        let mark = BlameMark::new(commit.map(|commit| changed(commit, now)));
        let this = this.clone();
        let on_hover = move |hovered, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.hover_blame(row, hovered, cx))
                .ok();
        };
        let mark = mark.on_hover(("blame", row), Rc::new(on_hover));
        Some(mark.edges(beside.starts, beside.ends).banded(beside.banded))
    }
}

fn changed(commit: &LineCommit, now: SystemTime) -> Changed {
    Changed {
        by: commit.author.clone(),
        login: commit.login().map(|login| login.to_owned().into()),
        age: age_or_now(now, commit.written),
        recency: recency(now, commit.written),
    }
}

/// What's beside each of `rows`, which are some of `whole`, the file's rows with nothing folded.
fn beside(document: &Document, rows: &[Row], whole: &[Row]) -> Vec<Option<Beside>> {
    let commit = |(side, line): Place| document.line_commit(side, line).map(|it| &it.sha);
    let mut places = whole.iter().filter_map(|row| place(document, row));
    let mut banded = false;
    let mut run = None;
    let mut beside: Vec<Option<Beside>> = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(line) = place(document, row) else {
            beside.push(None);
            continue;
        };
        for passed in places.by_ref() {
            let from = commit(passed);
            banded ^= run.is_some_and(|run| run != from);
            run = Some(from);
            if passed == line {
                break;
            }
        }
        let above = beside.last_mut().and_then(Option::as_mut);
        let above = above.filter(|above| commit(above.line) == commit(line));
        let starts = above.is_none();
        if let Some(above) = above {
            above.ends = false;
        }
        beside.push(Some(Beside {
            line,
            starts,
            ends: true,
            banded,
        }));
    }
    beside
}

/// `None` for a row that isn't one line of the file, and for the empty one after the last line's
/// ending, which Git doesn't count.
fn place(document: &Document, row: &Row) -> Option<Place> {
    match *row {
        Row::Line { line, .. } => {
            let text = document.text();
            let counted = text.line_to_byte(line) < text.len_bytes();
            counted.then_some((DocumentSide::New, line))
        }
        Row::Removed { line, .. } => Some((DocumentSide::Base, line)),
        _ => None,
    }
}
