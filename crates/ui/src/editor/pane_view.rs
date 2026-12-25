//! What the editor keeps of a conflicted file's sides: the sides, what they started from and
//! where they come from, and for the three panes, the rows lined up with them, the names over
//! them and whether there's room for them.

mod slide;

use std::{ops::Range, rc::Rc};

use components::ClosedPanesState;
use gpui::{App, Entity, SharedString, Subscription};
use model::{
    ConflictDocuments, ConflictSide, Document, DocumentSide, LinesStamp, Rope, SyntaxViewport,
    TokenSpan,
};
use theme::{Dp, dp};

pub(super) use self::slide::Landing;
use self::slide::Sliding;
use super::{
    conflicts::{Conflicts, Framed},
    panes::{InBand, Panes, SideCell},
    rows::Row,
    side_lines::{self, Base, SideLine, Sided},
    syntax::{PaneRows, SyntaxRequest, coalesced},
};
use crate::text_editing::movement;

/// An editor slimmer than this shows conflicts inline, since three panes of it would each be
/// too slim to read code in.
pub(super) const NARROW: Dp = dp(900.);

/// The lines of its own among those a side shows in a conflict, and where each is there.
fn own_lines(lines: &[SideLine]) -> impl Iterator<Item = (usize, SideLine)> {
    let own = |(_, line): &(usize, SideLine)| matches!(line, SideLine::Own { .. });
    lines.iter().copied().enumerate().filter(own)
}

/// Where the sides' document holds ours and theirs, in the panes' order.
const SIDES: [DocumentSide; 2] = [DocumentSide::Base, DocumentSide::New];

/// Where `side` is in the panes' order, ours then theirs.
pub(super) fn nth_side(side: ConflictSide) -> usize {
    usize::from(side != ConflictSide::Ours)
}

/// The text's lines and its conflicts as they show.
type SidedFrom = (LinesStamp, Vec<Framed>);

#[derive(Default)]
pub(super) struct PaneView {
    /// The conflicted file's two sides, ours as the document's base and theirs as its text.
    sides: Option<Entity<Document>>,
    /// What both sides started from, as its text.
    base: Option<Entity<Document>>,
    /// What each side changed in it, which stays the same while the merged text is edited.
    changes: Option<Base>,
    /// Where each side comes from, ours then theirs, while Git is partway through something.
    places: Option<[SharedString; 2]>,
    viewport: SyntaxViewport,
    /// What each side shows in the conflicts, and what it was worked out from.
    sided: Option<(SidedFrom, Rc<Sided>)>,
    /// The rows, and what they were lined up from, while the panes show.
    aligned: Option<(Rc<Sided>, Panes)>,
    /// What Git calls ours and theirs, kept once the last conflict that says so is settled.
    names: [String; 2],
    /// Whether the editor is too slim for three panes, so the conflicts show inline.
    pub(super) narrow: bool,
    sliding: Option<Sliding>,
    slides: usize,
    /// Whether each pane is as tall as its own lines, and what they then last drew.
    pub(super) closes: bool,
    pub(super) closed: ClosedPanesState,
    /// Repaints when the documents' colors arrive, after their lines.
    _colored: Vec<Subscription>,
}

impl PaneView {
    /// Takes a conflicted file's sides, as `Projects::open_conflict_sides` reads them, and what
    /// repaints the editor when their colors arrive. None takes them away.
    pub(super) fn set_sides(
        &mut self,
        opened: Option<ConflictDocuments>,
        colored: Vec<Subscription>,
        cx: &App,
    ) {
        (self.sides, self.base) = match opened {
            Some(opened) => (Some(opened.sides), opened.base),
            None => (None, None),
        };
        self.changes = (self.sides.as_ref().zip(self.base.as_ref())).map(|(sides, base)| {
            let sides = sides.read(cx);
            let files = SIDES.map(|side| sides.side_text(side).to_string());
            let files = files.each_ref().map(String::as_str);
            Base::new(base.read(cx).text().clone(), files)
        });
        self._colored = colored;
        self.aligned = None;
        self.sided = None;
    }

    /// Forgets the file's sides, for another file.
    pub(super) fn forget_sides(&mut self) {
        *self = Self {
            narrow: self.narrow,
            places: self.places.take(),
            ..Self::default()
        };
    }

    pub(super) fn has_sides(&self) -> bool {
        self.sides.is_some()
    }

    /// Takes where each side comes from, as `InProgress::sides` gives them. Whether that
    /// changed them.
    pub(super) fn set_places(&mut self, places: Option<[SharedString; 2]>) -> bool {
        let changed = self.places != places;
        self.places = places;
        changed
    }

    /// Where `side` comes from, such as a branch or a commit, when Git says.
    pub(super) fn place(&self, side: ConflictSide) -> Option<&SharedString> {
        let place = &self.places.as_ref()?[nth_side(side)];
        (!place.is_empty()).then_some(place)
    }

    /// The side Git has no copy of the file on, when the other has one, which is the side that
    /// deleted it.
    pub(super) fn deleted_side(&self, cx: &App) -> Option<ConflictSide> {
        let sides = self.sides.as_ref()?.read(cx);
        match SIDES.map(|side| sides.source_snapshot(side).present) {
            [true, false] => Some(ConflictSide::Theirs),
            [false, true] => Some(ConflictSide::Ours),
            _ => None,
        }
    }

    /// The whole text of `side`'s file.
    pub(super) fn side_text<'a>(&self, side: ConflictSide, cx: &'a App) -> Option<&'a Rope> {
        Some(
            self.sides
                .as_ref()?
                .read(cx)
                .side_text(SIDES[nth_side(side)]),
        )
    }

    /// Whether the panes have the sides to show and the room to show them in.
    pub(super) fn can_show(&self) -> bool {
        self.sides.is_some() && !self.narrow
    }

    /// Whether the panes are what's showing.
    pub(super) fn shows(&self) -> bool {
        self.aligned.is_some()
    }

    /// What each side shows in the `conflicts` of `document`, worked out again only when its lines
    /// or how a conflict shows changed.
    pub(super) fn sided(
        &mut self,
        document: &Document,
        conflicts: &Conflicts,
        cx: &App,
    ) -> Rc<Sided> {
        let (stamp, framed) = (document.lines_stamp(), conflicts.framed());
        let kept = self.sided.as_ref();
        if let Some((_, sided)) = kept.filter(|((at, of), _)| *at == stamp && of == framed) {
            return sided.clone();
        }
        let files = self.sides.as_ref().map(|sides| {
            let sides = sides.read(cx);
            SIDES.map(|side| sides.side_text(side).to_string())
        });
        let sided = Rc::new(Sided::new(
            document.text(),
            conflicts.unsettled(),
            conflicts.framed(),
            files
                .as_ref()
                .map(|files| files.each_ref().map(String::as_str)),
            self.changes.as_ref(),
        ));
        self.sided = Some(((stamp, framed.to_vec()), sided.clone()));
        sided
    }

    /// The `nth` line of its own that `side` shows in the `conflict`th.
    pub(super) fn own_line(
        &self,
        conflict: usize,
        side: ConflictSide,
        nth: usize,
    ) -> Option<SideLine> {
        let (_, sided) = self.sided.as_ref()?;
        let lines = &sided.conflicts.get(conflict)?.sides[nth_side(side)];
        own_lines(lines).nth(nth).map(|(_, line)| line)
    }

    /// The panes' rows for `document` and its `conflicts` as they are now, lined up again only
    /// when its lines or how a conflict shows changed.
    pub(super) fn rows(
        &mut self,
        document: &Document,
        conflicts: &Conflicts,
        cx: &App,
    ) -> Option<Vec<Row>> {
        let sided = self.sided(document, conflicts, cx);
        let kept = self.aligned.as_ref();
        if kept.is_none_or(|(from, _)| !Rc::ptr_eq(from, &sided)) {
            let changes = &document.diff().changes;
            let added = |line: usize| {
                let after = changes.partition_point(|change| change.new.end <= line);
                changes
                    .get(after)
                    .is_some_and(|change| change.new.contains(&line))
            };
            let panes = Panes::new(
                document.text(),
                &sided.conflicts,
                sided.files.as_ref()?,
                added,
            );
            self.aligned = Some((sided, panes));
        }
        Some(self.aligned.as_ref()?.1.rows.clone())
    }

    /// Stops showing the panes.
    pub(super) fn leave(&mut self) {
        self.aligned = None;
    }

    /// Keeps what Git calls each side, which the `conflicts`' marker lines say while there are
    /// any.
    pub(super) fn remember_names(&mut self, conflicts: &[Framed]) {
        if let Some(first) = conflicts.first() {
            let name = |side| first.conflict.label(side).to_owned();
            self.names = [name(ConflictSide::Ours), name(ConflictSide::Theirs)];
        }
    }

    /// What ours and theirs are called, while the panes show: where ours comes from, since Git only
    /// ever calls it HEAD, and theirs as the marker lines say, or as they would. Those of a conflict
    /// that was started over only say `theirs`.
    pub(super) fn names(&self) -> Option<[String; 2]> {
        self.aligned.as_ref().map(|_| self.called())
    }

    /// [`Self::names`], whether or not the panes show.
    pub(super) fn called(&self) -> [String; 2] {
        let [ours, theirs] = self.names.clone();
        let place = |side| self.place(side).map(SharedString::to_string);
        let theirs = Some(theirs).filter(|theirs| !["", "theirs"].contains(&theirs.as_str()));
        [
            place(ConflictSide::Ours).unwrap_or(ours),
            theirs.or(place(ConflictSide::Theirs)).unwrap_or_default(),
        ]
    }

    /// The `index`th row and what ours and theirs show beside it.
    pub(super) fn row(&self, index: usize) -> Option<(&Row, [SideCell; 2])> {
        let (_, panes) = self.aligned.as_ref()?;
        Some((panes.rows.get(index)?, *panes.sides.get(index)?))
    }

    /// The rows each conflict takes in the panes, its bar first.
    pub(super) fn bands(&self) -> &[Range<usize>] {
        let panes = self.aligned.as_ref().map(|(_, panes)| panes);
        panes.map_or(&[], |panes| &panes.bands)
    }

    /// How many lines ours and theirs show in the `conflict`th.
    pub(super) fn shown_lines(&self, conflict: usize) -> [usize; 2] {
        let sided = self.sided.as_ref().map(|(_, sided)| sided);
        let conflict = sided.and_then(|sided| sided.conflicts.get(conflict));
        conflict.map_or([0; 2], |it| it.sides.each_ref().map(Vec::len))
    }

    /// Where the `index`th row is in a conflict, if it's in one.
    pub(super) fn in_band(&self, index: usize) -> Option<InBand> {
        self.aligned.as_ref()?.1.in_band(index)
    }

    /// Line `line` of `side`'s file, from the byte it starts at, and the spans that color it.
    pub(super) fn side_line<'a>(
        &self,
        side: ConflictSide,
        line: usize,
        cx: &'a App,
    ) -> Option<(&'a [TokenSpan], usize, String)> {
        let sides = self.sides.as_ref()?.read(cx);
        let held = SIDES[nth_side(side)];
        let (start, text) = movement::line(sides.side_text(held), line);
        Some((sides.syntax_spans(&self.viewport, held), start, text))
    }

    /// Line `line` of what both sides started from, as [`Self::side_line`] gives a side's.
    pub(super) fn base_line<'a>(
        &self,
        line: usize,
        cx: &'a App,
    ) -> Option<(&'a [TokenSpan], usize, String)> {
        let base = self.base.as_ref()?.read(cx);
        let (start, text) = movement::line(base.text(), line);
        let spans = base.syntax_spans(&self.viewport, DocumentSide::New);
        Some((spans, start, text))
    }

    /// The lines of `file`, which is a side's or what both started from, that the sides' cells of
    /// ours' `rows` and theirs show.
    pub(super) fn lines_beside(&self, file: ConflictSide, rows: [Range<usize>; 2]) -> Vec<usize> {
        let Some((_, panes)) = &self.aligned else {
            return Vec::new();
        };
        let cells = side_lines::SIDES.into_iter().zip(rows).enumerate();
        cells
            .flat_map(|(nth, (side, rows))| {
                panes.sides[rows]
                    .iter()
                    .map(move |cells| (side, cells[nth]))
            })
            .filter_map(|(side, cell)| match cell {
                SideCell::Line(line) => (side == file).then_some(line),
                SideCell::Conflict(line) => line.of(file, side),
                SideCell::Gap => None,
            })
            .collect()
    }

    /// What to ask the documents of the sides and of what they started from for: the colors of
    /// the rows `in_view` and those around them, when the ones in view aren't colored yet.
    /// `lines` gives the lines of a file that some rows show.
    pub(super) fn syntax_requests(
        &self,
        lines: impl Fn(ConflictSide, &PaneRows) -> Vec<usize>,
        in_view: Option<[PaneRows; 2]>,
        cx: &App,
    ) -> Vec<SyntaxRequest> {
        let Some([visible, around]) = in_view else {
            return Vec::new();
        };
        let request = |held: &Entity<Document>, files: &[(ConflictSide, DocumentSide)]| {
            let document = held.read(cx);
            let needed = files.iter().filter_map(|&(file, side)| {
                let text = document.side_text(side);
                let ranges = |rows: &PaneRows| {
                    let lines = lines(file, rows).into_iter();
                    coalesced(
                        lines
                            .filter_map(|line| movement::line_bytes(text, line))
                            .collect(),
                    )
                };
                let shown = ranges(&visible);
                let needed = !shown.is_empty()
                    && document.syntax_viewport_needs(&self.viewport, side, &shown);
                needed.then(|| (side, ranges(&around)))
            });
            SyntaxRequest {
                document: held.clone(),
                viewport: self.viewport.clone(),
                syntax: needed.collect(),
                analysis: None,
            }
        };
        let (ours, theirs) = (ConflictSide::Ours, ConflictSide::Theirs);
        let sides = [(ours, SIDES[0]), (theirs, SIDES[1])];
        let base = [(ConflictSide::Base, DocumentSide::New)];
        let sides = self.sides.iter().map(|held| request(held, &sides));
        let base = self.base.iter().map(|held| request(held, &base));
        sides.chain(base).collect()
    }
}
