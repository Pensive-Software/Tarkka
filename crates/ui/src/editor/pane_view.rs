//! What the editor keeps for the three panes: the conflicted file's sides and where they come
//! from, the rows lined up with them, the names over them, whether there's room for them, and an
//! accepted side's lines crossing into the result.

use std::ops::Range;

use gpui::{App, Entity, Pixels, SharedString, Subscription, Task};
use model::{
    Conflict, ConflictSide, Document, DocumentSide, LinesStamp, Rope, SyntaxViewport, TokenSpan,
};
use theme::{Dp, dp};

use super::{
    panes::{Panes, SideCell},
    rows::Row,
    syntax::{SyntaxRequest, coalesced},
};
use crate::text_editing::movement;

/// An editor slimmer than this shows conflicts inline, since three panes of it would each be
/// too slim to read code in.
const NARROW: Dp = dp(900.);

/// Where the sides' document holds ours and theirs, in the panes' order.
const SIDES: [DocumentSide; 2] = [DocumentSide::Base, DocumentSide::New];

/// Where `side` is in the panes' order, ours then theirs.
fn nth(side: ConflictSide) -> usize {
    usize::from(side != ConflictSide::Ours)
}

/// Where the lines crossing from a side into the result land.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Landing {
    /// In the band of the conflict, which waits for its other side's answer.
    Band(usize),
    /// On these lines of the result, which settling the conflict just wrote.
    Lines(Range<usize>),
}

/// An accepted side's lines on their way into the result.
struct Sliding {
    from: ConflictSide,
    to: Landing,
    /// Names the animation, so the next slide starts from its beginning.
    nth: usize,
    _landed: Task<()>,
}

#[derive(Default)]
pub(super) struct PaneView {
    /// The conflicted file's two sides, ours as the document's base and theirs as its text.
    sides: Option<Entity<Document>>,
    /// Where each side comes from, ours then theirs, while Git is partway through something.
    places: Option<[SharedString; 2]>,
    viewport: SyntaxViewport,
    /// The rows, and the lines they were lined up from, while the panes show.
    aligned: Option<(LinesStamp, Panes)>,
    /// What Git calls ours and theirs, kept once the last conflict that says so is settled.
    names: [String; 2],
    /// Whether the editor is too slim for three panes.
    narrow: bool,
    sliding: Option<Sliding>,
    slides: usize,
    /// Repaints when the sides' colors arrive, after their lines.
    _colored: Option<Subscription>,
}

impl PaneView {
    /// Takes a conflicted file's two sides, as `Projects::open_conflict_sides` reads them, and
    /// what repaints the editor when their colors arrive. None takes them away.
    pub(super) fn set_sides(
        &mut self,
        sides: Option<Entity<Document>>,
        colored: Option<Subscription>,
    ) {
        self.sides = sides;
        self._colored = colored;
        self.aligned = None;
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
        let place = &self.places.as_ref()?[nth(side)];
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
        Some(self.sides.as_ref()?.read(cx).side_text(SIDES[nth(side)]))
    }

    /// Whether the panes have the sides to show and the room to show them in.
    pub(super) fn can_show(&self) -> bool {
        self.sides.is_some() && !self.narrow
    }

    /// Whether the panes are what's showing.
    pub(super) fn shows(&self) -> bool {
        self.aligned.is_some()
    }

    /// The panes' rows for `document` and its `conflicts` as they are now, lined up again only
    /// when its lines changed.
    pub(super) fn rows(
        &mut self,
        document: &Document,
        conflicts: &[Conflict],
        cx: &App,
    ) -> Option<Vec<Row>> {
        let sides = self.sides.as_ref()?.read(cx);
        let stamp = document.lines_stamp();
        if self.aligned.as_ref().map(|(from, _)| *from) != Some(stamp) {
            let [ours, theirs] = SIDES.map(|side| sides.side_text(side).to_string());
            let changes = &document.diff().changes;
            let added = |line: usize| {
                let after = changes.partition_point(|change| change.new.end <= line);
                changes
                    .get(after)
                    .is_some_and(|change| change.new.contains(&line))
            };
            let panes = Panes::new(document.text(), conflicts, [&ours, &theirs], added);
            self.aligned = Some((stamp, panes));
        }
        Some(self.aligned.as_ref()?.1.rows.clone())
    }

    /// Stops showing the panes.
    pub(super) fn leave(&mut self) {
        self.aligned = None;
    }

    /// Keeps what Git calls each side, which the `conflicts`' marker lines say while there are
    /// any.
    pub(super) fn remember_names(&mut self, conflicts: &[Conflict]) {
        if let Some(first) = conflicts.first() {
            let name = |side| first.label(side).to_owned();
            self.names = [name(ConflictSide::Ours), name(ConflictSide::Theirs)];
        }
    }

    /// What Git calls ours and theirs, while the panes show. Without marker lines to say, they're
    /// named as the markers would name them.
    pub(super) fn names(&self) -> Option<[String; 2]> {
        self.aligned.as_ref()?;
        Some(match &self.places {
            Some([_, theirs]) if self.names.iter().all(String::is_empty) => {
                ["HEAD".to_owned(), theirs.to_string()]
            }
            _ => self.names.clone(),
        })
    }

    /// Follows the editor's `width` at `rem_size`: under [`NARROW`] the conflicts show inline.
    /// Whether that changed which they do.
    pub(super) fn follow_width(&mut self, width: Pixels, rem_size: Pixels) -> bool {
        let narrow = width > Pixels::ZERO && width < NARROW.to_pixels(rem_size);
        let changed = narrow != self.narrow;
        self.narrow = narrow;
        changed
    }

    /// The `index`th row and what ours and theirs show beside it.
    pub(super) fn row(&self, index: usize) -> Option<(&Row, [SideCell; 2])> {
        let (_, panes) = self.aligned.as_ref()?;
        Some((panes.rows.get(index)?, *panes.sides.get(index)?))
    }

    /// Whether the `index`th row is the last of its conflict's band.
    pub(super) fn ends_band(&self, index: usize) -> bool {
        let next = self
            .aligned
            .as_ref()
            .and_then(|(_, panes)| panes.rows.get(index + 1));
        !matches!(next, Some(Row::Band { nth, .. }) if *nth > 0)
    }

    /// Line `line` of `side`'s file, from the byte it starts at, and the spans that color it.
    pub(super) fn side_line<'a>(
        &self,
        side: ConflictSide,
        line: usize,
        cx: &'a App,
    ) -> Option<(&'a [TokenSpan], usize, String)> {
        let sides = self.sides.as_ref()?.read(cx);
        let held = SIDES[nth(side)];
        let (start, text) = movement::line(sides.side_text(held), line);
        Some((sides.syntax_spans(&self.viewport, held), start, text))
    }

    /// Starts the lines `from` a side crossing into the result, where they land at `to`. `land`
    /// makes what lands them, given the slide's number to pass to [`Self::land`].
    pub(super) fn slide(
        &mut self,
        from: ConflictSide,
        to: Landing,
        land: impl FnOnce(usize) -> Task<()>,
    ) {
        self.slides += 1;
        let nth = self.slides;
        self.sliding = Some(Sliding {
            from,
            to,
            nth,
            _landed: land(nth),
        });
    }

    /// Lands the `nth` slide, if it's still the one under way. Whether it was.
    pub(super) fn land(&mut self, nth: usize) -> bool {
        let landing = self.sliding.as_ref().is_some_and(|it| it.nth == nth);
        if landing {
            self.sliding = None;
        }
        landing
    }

    /// Drops a slide under way, as an edit does, since its lines may have moved.
    pub(super) fn stop_sliding(&mut self) {
        self.sliding = None;
    }

    /// Where lines are crossing into the result, and from which side.
    #[cfg(test)]
    pub(super) fn sliding(&self) -> Option<(ConflictSide, Landing)> {
        let sliding = self.sliding.as_ref()?;
        Some((sliding.from, sliding.to.clone()))
    }

    /// The line of the merged text crossing into the result on `row`, the side it's from, and
    /// the slide's number. `conflicts` are the merged text's.
    pub(super) fn crossing(
        &self,
        row: &Row,
        conflicts: &[Conflict],
    ) -> Option<(ConflictSide, usize, usize)> {
        let sliding = self.sliding.as_ref()?;
        let line = match (row, &sliding.to) {
            (Row::Band { conflict, nth }, Landing::Band(landing)) if conflict == landing => {
                let found = conflicts.get(*conflict)?;
                found.side(sliding.from).nth(*nth)?
            }
            (Row::Line { line, .. }, Landing::Lines(lines)) if lines.contains(line) => *line,
            _ => return None,
        };
        Some((sliding.from, line, sliding.nth))
    }

    /// The lines of the merged text that the sides' cells of `rows` show, which need its colors
    /// as the result's own lines do.
    pub(super) fn merged_lines_beside(&self, rows: Range<usize>) -> Vec<usize> {
        let Some((_, panes)) = &self.aligned else {
            return Vec::new();
        };
        let cells = panes.sides[rows].iter().flatten();
        cells
            .filter_map(|cell| match cell {
                SideCell::Conflict { line, .. } => Some(*line),
                _ => None,
            })
            .collect()
    }

    /// What to ask the sides' document for: the colors of their lines in view and a few rows
    /// around them, when the ones in view aren't colored yet. `in_view` gives the rows in view,
    /// and those around them, among the first rows it's given.
    pub(super) fn syntax_request(
        &self,
        in_view: impl FnOnce(usize) -> Option<(Range<usize>, Range<usize>)>,
        cx: &App,
    ) -> Option<SyntaxRequest> {
        let (Some((_, panes)), Some(sides)) = (&self.aligned, &self.sides) else {
            return None;
        };
        let (visible, around) = in_view(panes.sides.len())?;
        let document = sides.read(cx);
        let ranges = |pane: usize, side: DocumentSide, rows: Range<usize>| {
            let lines = panes.sides[rows]
                .iter()
                .filter_map(|cells| match cells[pane] {
                    SideCell::Line(line) => Some(line),
                    _ => None,
                });
            let text = document.side_text(side);
            coalesced(
                lines
                    .filter_map(|line| movement::line_bytes(text, line))
                    .collect(),
            )
        };
        let syntax = SIDES
            .into_iter()
            .enumerate()
            .filter_map(|(pane, side)| {
                let shown = ranges(pane, side, visible.clone());
                let needed = !shown.is_empty()
                    && document.syntax_viewport_needs(&self.viewport, side, &shown);
                needed.then(|| (side, ranges(pane, side, around.clone())))
            })
            .collect();
        Some(SyntaxRequest {
            document: sides.clone(),
            viewport: self.viewport.clone(),
            syntax,
            analysis: None,
        })
    }
}
