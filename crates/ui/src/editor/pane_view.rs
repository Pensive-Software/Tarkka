//! The three panes a conflicted file opens in: when they show, the names over them, what ours
//! and theirs draw beside each of the result's rows, and an accepted side's lines crossing into
//! the result.

use std::ops::Range;

use components::{
    Answer, AnswerButtons, DiffRow, IconName, LineKind, Pane, PaneGap, PaneHeads, PaneRow,
    SideLine, Unresolved,
};
use gpui::{
    AnyElement, App, Context, ElementId, Entity, Subscription, Task, WeakEntity, Window, div,
    prelude::*,
};
use model::{ConflictSide, Document, DocumentSide, SyntaxViewport};
use serde::{Deserialize, Serialize};
use settings::{AnySetting, Choice, Control, Page, Setting, Settings};
use theme::{ActiveTheme, Dp, dp};

use super::{
    CATEGORY, Editor,
    display_line::{DisplayLine, Underlines, runs},
    line::LineElement,
    panes::{Panes, SideCell},
    rows::Row,
    syntax::{SyntaxRequest, coalesced, foregrounds},
};
use crate::text_editing::movement;

/// An editor slimmer than this shows conflicts inline, since three panes of it would each be
/// too slim to read code in.
const NARROW: Dp = dp(900.);

/// Where the sides' document holds ours and theirs, in the panes' order.
const SIDES: [DocumentSide; 2] = [DocumentSide::Base, DocumentSide::New];

/// The pane `side` shows in.
fn pane(side: ConflictSide) -> Pane {
    match side {
        ConflictSide::Theirs => Pane::Theirs,
        _ => Pane::Ours,
    }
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

/// How a conflicted file's conflicts are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConflictLayout {
    /// Ours, the result and theirs side by side, when the editor is wide enough.
    Panes,
    /// Each conflict's sides one above the other in the file.
    Inline,
}

pub(crate) static CONFLICT_LAYOUT: Setting<ConflictLayout> = Setting {
    key: "editor.conflict_layout",
    name: "Conflicts",
    description: "Panes shows our side, the result and their side next to each other when the \
                  editor is wide enough. Inline shows each conflict's sides one above the other \
                  in the file",
    default: ConflictLayout::Panes,
    control: Control::Segmented(|_, _| {
        vec![
            Choice::new(ConflictLayout::Panes, "Panes"),
            Choice::new(ConflictLayout::Inline, "Inline"),
        ]
    }),
};

pub(crate) fn declare_settings(cx: &mut App) {
    let settings: [&'static dyn AnySetting; 1] = [&CONFLICT_LAYOUT];
    Settings::declare(Page::new(&CATEGORY, "Conflicts"), settings, cx);
}

/// What the editor keeps for the three panes.
#[derive(Default)]
pub(super) struct PaneView {
    /// The conflicted file's two sides, ours as the document's base and theirs as its text.
    sides: Option<Entity<Document>>,
    viewport: SyntaxViewport,
    /// The rows, and the lines they were lined up from, while the panes show.
    aligned: Option<(model::LinesStamp, Panes)>,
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
    /// Forgets the file's sides, for another file.
    pub(super) fn forget_sides(&mut self) {
        *self = Self {
            narrow: self.narrow,
            ..Self::default()
        };
    }
}

impl Editor {
    /// Gives the editor a conflicted file's two sides, as `Projects::open_conflict_sides` reads
    /// them, which the three panes need. None takes them away.
    pub fn set_conflict_sides(&mut self, sides: Option<Entity<Document>>, cx: &mut Context<Self>) {
        self.panes._colored = sides
            .as_ref()
            .map(|sides| cx.observe(sides, |_, _, cx| cx.notify()));
        self.panes.sides = sides;
        self.panes.aligned = None;
        self.update_rows(cx);
    }

    /// Whether the conflicted file's sides are read, so the panes can show.
    pub fn has_conflict_sides(&self) -> bool {
        self.panes.sides.is_some()
    }

    /// Whether the three panes are what's showing.
    pub fn shows_panes(&self) -> bool {
        self.panes.aligned.is_some()
    }

    /// Lays the conflicts out again after the layout setting changed.
    pub fn conflict_layout_changed(&mut self, cx: &mut Context<Self>) {
        self.update_rows(cx);
        self.reveal_cursor(cx);
    }

    /// Whether the three panes should show: the file is conflicted, its sides are read, the
    /// setting asks for panes and there's room for them.
    pub(super) fn wants_panes(&self, cx: &App) -> bool {
        self.conflicted
            && self.editable(cx)
            && self.panes.sides.is_some()
            && !self.panes.narrow
            && CONFLICT_LAYOUT.get_in(self.scope, cx) == ConflictLayout::Panes
    }

    /// The panes' rows for the document as it is now, lined up again only when its lines changed.
    pub(super) fn pane_rows(&mut self, cx: &App) -> Option<Vec<Row>> {
        let (document, sides) = (self.document.as_ref()?.read(cx), self.panes.sides.as_ref()?);
        let stamp = document.lines_stamp();
        if self.panes.aligned.as_ref().map(|(from, _)| *from) != Some(stamp) {
            let sides = sides.read(cx);
            let [ours, theirs] = SIDES.map(|side| sides.side_text(side).to_string());
            let changes = &document.diff().changes;
            let added = |line: usize| {
                let after = changes.partition_point(|change| change.new.end <= line);
                changes
                    .get(after)
                    .is_some_and(|change| change.new.contains(&line))
            };
            let conflicts = self.conflicts.all();
            let panes = Panes::new(document.text(), conflicts, [&ours, &theirs], added);
            self.panes.aligned = Some((stamp, panes));
        }
        Some(self.panes.aligned.as_ref()?.1.rows.clone())
    }

    /// Keeps what Git calls each side, which the conflicts' marker lines say while there are any.
    pub(super) fn remember_side_names(&mut self) {
        if let Some(first) = self.conflicts.all().first() {
            let name = |side| first.label(side).to_owned();
            self.panes.names = [name(ConflictSide::Ours), name(ConflictSide::Theirs)];
        }
    }

    /// Stops showing the panes.
    pub(super) fn leave_panes(&mut self) {
        self.panes.aligned = None;
    }

    /// Follows the editor's width, read from the last frame: under [`NARROW`] the conflicts show
    /// inline.
    pub(super) fn follow_width(&mut self, window: &Window, cx: &mut Context<Self>) {
        let width = self.list.viewport_bounds().size.width;
        let narrow = width > gpui::Pixels::ZERO && width < NARROW.to_pixels(window.rem_size());
        if narrow != self.panes.narrow {
            self.panes.narrow = narrow;
            self.update_rows(cx);
        }
    }

    /// Shows the lines `from` a side crossing into the result, where they land at `to`. Nothing
    /// moves outside the three panes, where a side's lines are already in the file.
    pub(super) fn slide(&mut self, from: ConflictSide, to: Landing, cx: &mut Context<Self>) {
        if !self.shows_panes() {
            return;
        }
        self.panes.slides += 1;
        let nth = self.panes.slides;
        let landed = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PaneRow::SLIDE).await;
            this.update(cx, |this, cx| {
                if this.panes.sliding.as_ref().is_some_and(|it| it.nth == nth) {
                    this.panes.sliding = None;
                    cx.notify();
                }
            })
            .ok();
        });
        self.panes.sliding = Some(Sliding {
            from,
            to,
            nth,
            _landed: landed,
        });
        cx.notify();
    }

    /// Drops a slide under way, as an edit does, since its lines may have moved.
    pub(super) fn stop_sliding(&mut self) {
        self.panes.sliding = None;
    }

    /// Where lines are crossing into the result, and from which side.
    #[cfg(test)]
    pub(super) fn sliding(&self) -> Option<(ConflictSide, Landing)> {
        let sliding = self.panes.sliding.as_ref()?;
        Some((sliding.from, sliding.to.clone()))
    }

    /// The line of the merged text crossing into the result on `row`, and the side it's from.
    fn crossing(&self, row: &Row) -> Option<(ConflictSide, usize, usize)> {
        let sliding = self.panes.sliding.as_ref()?;
        let line = match (row, &sliding.to) {
            (Row::Band { conflict, nth }, Landing::Band(landing)) if conflict == landing => {
                let found = self.conflicts.all().get(*conflict)?;
                found.side(sliding.from).nth(*nth)?
            }
            (Row::Line { line, .. }, Landing::Lines(lines)) if lines.contains(line) => *line,
            _ => return None,
        };
        Some((sliding.from, line, sliding.nth))
    }

    /// Whose text each pane holds, over the panes.
    pub(super) fn render_pane_heads(&self, cx: &App) -> Option<PaneHeads> {
        self.panes.aligned.as_ref()?;
        let file = self.document.as_ref()?.read(cx).path().file_name()?;
        let [ours, theirs] = self.panes.names.clone();
        Some(PaneHeads::new(
            ours,
            file.to_string_lossy().into_owned(),
            theirs,
        ))
    }

    /// The result's `center` on row `index` with ours to its left and theirs to its right, when
    /// the panes show. Otherwise `center` as it is.
    pub(super) fn beside_sides(
        &self,
        index: usize,
        center: AnyElement,
        this: &WeakEntity<Self>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let Some((_, panes)) = &self.panes.aligned else {
            return center;
        };
        let (Some(row), Some(&[ours, theirs])) = (panes.rows.get(index), panes.sides.get(index))
        else {
            return center;
        };
        let band = match row {
            Row::Band { conflict, nth } => Some((*conflict, *nth)),
            _ => None,
        };
        let side = |cell, side| self.render_side_cell(cell, side, band, this, window, cx);
        let panes_row = PaneRow::new(
            side(ours, ConflictSide::Ours),
            center,
            side(theirs, ConflictSide::Theirs),
        );
        // A conflict's band is edged above its first row and under its last.
        let panes_row = match band {
            Some((_, nth)) => {
                let last =
                    !matches!(panes.rows.get(index + 1), Some(Row::Band { nth, .. }) if *nth > 0);
                panes_row.band(nth == 0, last)
            }
            None => panes_row,
        };
        // A line crossing from a side is drawn over the row, and the result's own shows once
        // it lands.
        let crossing = self.crossing(row).and_then(|(from, line, nth)| {
            let line = self.merged_line(line, false, window, cx)?;
            let id = ElementId::Name(format!("slide-{nth}-{index}").into());
            Some((id, pane(from), line))
        });
        match crossing {
            Some((id, from, line)) => panes_row.crossing(id, from, line).into_any_element(),
            None => panes_row.into_any_element(),
        }
    }

    /// What ours or theirs shows on a row: its line there if it has one, and beside the first
    /// line of a conflict the buttons that answer for the side, or the answer it got.
    fn render_side_cell(
        &self,
        cell: SideCell,
        side: ConflictSide,
        band: Option<(usize, usize)>,
        this: &WeakEntity<Self>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let ours = side == ConflictSide::Ours;
        let document_side = if ours { SIDES[0] } else { SIDES[1] };
        let answer = band.and_then(|(conflict, _)| self.conflicts.answer(conflict, side));
        let line = match cell {
            SideCell::Gap => return PaneGap::new().in_band(band.is_some()).into_any_element(),
            SideCell::Line(line) => {
                let sides = self.panes.sides.as_ref().map(|sides| sides.read(cx));
                let read = sides.map(|sides| {
                    let (start, text) = movement::line(sides.side_text(document_side), line);
                    let spans = sides.syntax_spans(&self.panes.viewport, document_side);
                    self.read_only_line(spans, start, text, false, window, cx)
                });
                SideLine::new(
                    pane(side),
                    LineKind::Context,
                    Some(line + 1),
                    div().children(read),
                )
            }
            SideCell::Conflict { line, number } => {
                let dimmed = answer == Some(Answer::Dismissed);
                let read = self.merged_line(line, dimmed, window, cx);
                let number = number.map(|number| number + 1);
                SideLine::new(pane(side), LineKind::Conflict, number, div().children(read))
            }
        };
        // Beside the conflict's first row, where the side's lines start.
        let answers =
            band.filter(|(_, nth)| *nth == 0 && matches!(cell, SideCell::Conflict { .. }));
        let answers = answers.map(|(conflict, _)| {
            let this = this.clone();
            let (name, arrow) = if ours {
                ("ours", IconName::ChevronsRight)
            } else {
                ("theirs", IconName::ChevronsLeft)
            };
            let id = ElementId::Name(format!("pane-answer-{conflict}-{name}").into());
            AnswerButtons::new(id, arrow)
                .answer(answer)
                .compact(true)
                .mirrored(ours)
                .on_answer(move |answer, _, cx| {
                    this.update(cx, |this, cx| this.answer(conflict, side, answer, cx))
                        .ok();
                })
        });
        line.when_some(answers, SideLine::answers)
            .into_any_element()
    }

    /// The result's part of a conflict's band on its `nth` row: the lines of the side accepted
    /// so far, as they'll land, or a word that nothing is yet.
    pub(super) fn render_band(
        &self,
        conflict: usize,
        nth: usize,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let accepted = [ConflictSide::Ours, ConflictSide::Theirs]
            .into_iter()
            .find(|side| self.conflicts.answer(conflict, *side) == Some(Answer::Accepted));
        let found = self.conflicts.all().get(conflict);
        let line = accepted
            .zip(found)
            .and_then(|(side, found)| found.side(side).nth(nth))
            .and_then(|line| self.merged_line(line, false, window, cx));
        let content = match line {
            Some(line) => line.into_any_element(),
            None if nth == 0 && accepted.is_none() => Unresolved.into_any_element(),
            None => div().into_any_element(),
        };
        DiffRow::new(LineKind::Conflict, None, content)
            .narrow(true)
            .into_any_element()
    }

    /// Line `line` of the merged text, to read and not to edit.
    fn merged_line(
        &self,
        line: usize,
        dimmed: bool,
        window: &Window,
        cx: &App,
    ) -> Option<LineElement> {
        let document = self.document.as_ref()?.read(cx);
        let (start, text) = movement::line(document.text(), line);
        let spans = document.syntax_spans(&self.syntax_viewport, DocumentSide::New);
        Some(self.read_only_line(spans, start, text, dimmed, window, cx))
    }

    /// A line that's there to read: `text`, which starts at byte `start` of what `spans` color.
    fn read_only_line(
        &self,
        spans: &[model::TokenSpan],
        start: usize,
        text: String,
        dimmed: bool,
        window: &Window,
        cx: &App,
    ) -> LineElement {
        let colors = &cx.theme().colors;
        let mut base = window.text_style().to_run(text.len());
        let foregrounds = if dimmed {
            base.color = colors.text_disabled;
            Vec::new()
        } else {
            foregrounds(spans, start, &text, &colors.syntax)
        };
        let underlines = Underlines {
            problems: &[],
            marked: None,
            link: None,
        };
        let styles = runs(&text, base, &foregrounds, &[], underlines);
        LineElement {
            display: DisplayLine::compose(start, text, styles, &[]).into(),
            fills: Vec::new(),
            scroll_x: self.scroll_x,
            interaction: None,
        }
    }

    /// The lines of the merged text that the sides' cells of `rows` show, which need its colors
    /// as the result's own lines do.
    pub(super) fn merged_lines_beside(&self, rows: Range<usize>) -> Vec<usize> {
        let Some((_, panes)) = &self.panes.aligned else {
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
    /// around them, when the ones in view aren't colored yet.
    pub(super) fn sides_syntax_request(&self, cx: &App) -> Option<SyntaxRequest> {
        let (Some((_, panes)), Some(sides)) = (&self.panes.aligned, &self.panes.sides) else {
            return None;
        };
        let (visible, around) = self.rows_in_view(panes.sides.len())?;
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
                    && document.syntax_viewport_needs(&self.panes.viewport, side, &shown);
                needed.then(|| (side, ranges(pane, side, around.clone())))
            })
            .collect();
        Some(SyntaxRequest {
            document: sides.clone(),
            viewport: self.panes.viewport.clone(),
            syntax,
            analysis: None,
        })
    }
}
