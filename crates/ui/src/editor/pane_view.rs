//! What the editor keeps of a conflicted file's sides, and how the three panes line up with them.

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

/// Each comes with where it is among `lines`.
fn own_lines(lines: &[SideLine]) -> impl Iterator<Item = (usize, SideLine)> {
    let own = |(_, line): &(usize, SideLine)| matches!(line, SideLine::Own { .. });
    lines.iter().copied().enumerate().filter(own)
}

/// Where the sides' document holds ours and theirs, in the panes' order.
const SIDES: [DocumentSide; 2] = [DocumentSide::Base, DocumentSide::New];

/// Ours then theirs.
pub(super) fn nth_side(side: ConflictSide) -> usize {
    usize::from(side != ConflictSide::Ours)
}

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
    /// `None` while the panes don't show.
    aligned: Option<(Rc<Sided>, Panes)>,
    /// Kept once the last conflict that names them is settled.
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
    /// `colored` repaints the editor when the sides' colors arrive. `None` takes the sides away.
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

    /// Returns whether they changed.
    pub(super) fn set_places(&mut self, places: Option<[SharedString; 2]>) -> bool {
        let changed = self.places != places;
        self.places = places;
        changed
    }

    /// Such as a branch or a commit. `None` when Git doesn't say.
    pub(super) fn place(&self, side: ConflictSide) -> Option<&SharedString> {
        let place = &self.places.as_ref()?[nth_side(side)];
        (!place.is_empty()).then_some(place)
    }

    /// `None` unless exactly one side has a copy of the file.
    pub(super) fn deleted_side(&self, cx: &App) -> Option<ConflictSide> {
        let sides = self.sides.as_ref()?.read(cx);
        match SIDES.map(|side| sides.source_snapshot(side).present) {
            [true, false] => Some(ConflictSide::Theirs),
            [false, true] => Some(ConflictSide::Ours),
            _ => None,
        }
    }

    pub(super) fn side_text<'a>(&self, side: ConflictSide, cx: &'a App) -> Option<&'a Rope> {
        Some(
            self.sides
                .as_ref()?
                .read(cx)
                .side_text(SIDES[nth_side(side)]),
        )
    }

    pub(super) fn can_show(&self) -> bool {
        self.sides.is_some() && !self.narrow
    }

    pub(super) fn shows(&self) -> bool {
        self.aligned.is_some()
    }

    /// Works them out again only when the document's lines or how a conflict shows changed.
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

    /// `nth` counts only the lines of the side's own.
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

    /// Lines them up again only when the document's lines or how a conflict shows changed.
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

    pub(super) fn leave(&mut self) {
        self.aligned = None;
    }

    /// Only the conflicts' marker lines say what Git calls each side, so the names are kept once
    /// there are none.
    pub(super) fn remember_names(&mut self, conflicts: &[Framed]) {
        if let Some(first) = conflicts.first() {
            let name = |side| first.conflict.label(side).to_owned();
            self.names = [name(ConflictSide::Ours), name(ConflictSide::Theirs)];
        }
    }

    /// `None` while the panes don't show. Ours is named by where it comes from, since Git only ever
    /// calls it HEAD, and theirs as the marker lines say, or as they would. Those of a conflict
    /// that was started over only say `theirs`, and a stash's say the same for every stash, so the
    /// place it was given goes before them.
    pub(super) fn names(&self) -> Option<[String; 2]> {
        self.aligned.as_ref().map(|_| self.called())
    }

    /// [`Self::names`], whether or not the panes show.
    pub(super) fn called(&self) -> [String; 2] {
        let [ours, theirs] = self.names.clone();
        let place = |side| self.place(side).map(SharedString::to_string);
        let given = place(ConflictSide::Theirs);
        let theirs = match theirs.as_str() {
            "" | "theirs" => given.unwrap_or_default(),
            "Stashed changes" => given.unwrap_or(theirs),
            _ => theirs,
        };
        [place(ConflictSide::Ours).unwrap_or(ours), theirs]
    }

    /// Returns what ours and theirs show beside the row too.
    pub(super) fn row(&self, index: usize) -> Option<(&Row, [SideCell; 2])> {
        let (_, panes) = self.aligned.as_ref()?;
        Some((panes.rows.get(index)?, *panes.sides.get(index)?))
    }

    /// Each conflict's bar comes first.
    pub(super) fn bands(&self) -> &[Range<usize>] {
        let panes = self.aligned.as_ref().map(|(_, panes)| panes);
        panes.map_or(&[], |panes| &panes.bands)
    }

    pub(super) fn shown_lines(&self, conflict: usize) -> [usize; 2] {
        let sided = self.sided.as_ref().map(|(_, sided)| sided);
        let conflict = sided.and_then(|sided| sided.conflicts.get(conflict));
        conflict.map_or([0; 2], |it| it.sides.each_ref().map(Vec::len))
    }

    pub(super) fn in_band(&self, index: usize) -> Option<InBand> {
        self.aligned.as_ref()?.1.in_band(index)
    }

    /// Returns the spans that color the line, the byte it starts at, and its text.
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

    /// Does what [`Self::side_line`] does, for what both sides started from.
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

    /// The lines of `file` that the sides' cells show in ours' `rows` and theirs. `file` is a
    /// side's or what both started from.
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

    /// Asks for the rows around those `in_view` too, but only when the ones in view aren't colored
    /// yet. `lines` gives the lines of a file that some rows show.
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
