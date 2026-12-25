//! How the editor shows a conflicted file in three panes: the settings for them, when they show,
//! and what each has on a row.

use components::{
    Answer, AnswerBar, AnswerButtons, ConflictEdge, DiffRow, IconName, LineKind, Pane, PaneGap,
    PaneHeads, PaneRow, ResultBar, after_layout,
};
use gpui::{
    AnyElement, App, Context, ElementId, SharedString, WeakEntity, Window, div, prelude::*,
};
use model::{ConflictDocuments, ConflictSide};
use serde::{Deserialize, Serialize};
use settings::{AnySetting, Choice, Control, Page, Setting, Settings};
use theme::Dp;

use super::{
    CATEGORY, Editor,
    given::other,
    line::LineElement,
    pane_view::{Landing, NARROW},
    panes::{InBand, SideCell},
    read_only::Look,
    render::read_only,
    rows::Row,
    side_lines::SIDES,
};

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

/// How the three panes show a result that nothing has gone into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmptyResult {
    /// As a line, which opens as lines go in. Each pane is as tall as its own lines.
    Closed,
    /// As room as tall as the sides, so lines stay level across the panes.
    Open,
}

pub(crate) static EMPTY_RESULT: Setting<EmptyResult> = Setting {
    key: "editor.empty_result",
    name: "Empty result",
    description: "In the panes, Closed shuts a conflict's result to a line until a side goes in. \
                  Open keeps it as tall as the sides, so lines stay level across the panes",
    default: EmptyResult::Closed,
    control: Control::Segmented(|_, _| {
        vec![
            Choice::new(EmptyResult::Closed, "Closed"),
            Choice::new(EmptyResult::Open, "Open"),
        ]
    }),
};

/// Whether accepting one side of a conflict settles it, with the other side dismissed.
pub(crate) static ACCEPTS_ONE: Setting<bool> = Setting {
    key: "editor.accepting_dismisses_other_side",
    name: "Accepting dismisses the other side",
    description: "Accepting one side of a conflict settles it. The arrow stays on the side that \
                  was dismissed, to add its lines too",
    default: false,
    control: Control::Toggle,
};

pub(crate) fn declare_settings(cx: &mut App) {
    let settings: [&'static dyn AnySetting; 3] = [&CONFLICT_LAYOUT, &EMPTY_RESULT, &ACCEPTS_ONE];
    Settings::declare(Page::new(&CATEGORY, "Conflicts"), settings, cx);
}

/// The pane `side` shows in.
pub(super) fn pane(side: ConflictSide) -> Pane {
    match side {
        ConflictSide::Theirs => Pane::Theirs,
        _ => Pane::Ours,
    }
}

/// The control that answers for `side` of the `conflict`th conflict, whose arrow points at the
/// result.
pub(crate) fn side_buttons(conflict: usize, side: ConflictSide) -> AnswerButtons {
    let (name, arrow) = match side {
        ConflictSide::Theirs => ("theirs", IconName::ChevronsLeft),
        _ => ("ours", IconName::ChevronsRight),
    };
    let id = ElementId::Name(format!("answer-{conflict}-{name}").into());
    AnswerButtons::new(id, arrow)
}

/// A line of the result that isn't in the text yet, or is on its way there.
pub(super) fn result_line(line: LineElement) -> DiffRow {
    DiffRow::new(LineKind::Context, None, line).narrow(true)
}

impl Editor {
    /// Gives the editor a conflicted file's sides, as `Projects::open_conflict_sides` reads
    /// them, which the three panes and the marks on each side's lines need. None takes them away.
    pub fn set_conflict_sides(
        &mut self,
        opened: Option<ConflictDocuments>,
        cx: &mut Context<Self>,
    ) {
        let documents = opened
            .iter()
            .flat_map(|it| [Some(&it.sides), it.base.as_ref()]);
        let colored = documents
            .flatten()
            .map(|document| cx.observe(document, |_, _, cx| cx.notify()))
            .collect();
        self.panes.set_sides(opened, colored, cx);
        self.find_whole_file(cx);
        self.update_rows(cx);
    }

    /// Says where each side of a conflict comes from, ours then theirs, as `InProgress::sides`
    /// gives them. None while Git isn't partway through anything.
    pub fn set_side_places(&mut self, places: Option<[SharedString; 2]>, cx: &mut Context<Self>) {
        if self.panes.set_places(places) {
            cx.notify();
        }
    }

    /// Whether the conflicted file's sides are read, so the panes can show.
    pub fn has_conflict_sides(&self) -> bool {
        self.panes.has_sides()
    }

    /// Whether the three panes are what's showing.
    pub fn shows_panes(&self) -> bool {
        self.panes.shows()
    }

    /// Shows a conflicted file as the conflict screen does: in the three panes whatever the layout
    /// setting says, with its answers there to take back once it's settled, and `room` under its
    /// last line for what's over it.
    pub fn on_conflict_screen(mut self, room: Dp) -> Self {
        self.on_conflict_screen = true;
        self.room_below = room;
        self
    }

    /// Lays the conflicts out again after the layout setting changed.
    pub fn conflict_layout_changed(&mut self, cx: &mut Context<Self>) {
        self.update_rows(cx);
        self.reveal_cursor(cx);
    }

    /// Whether the three panes should show: the file has conflicts, settled or not, its sides are
    /// read, the setting asks for panes, and there's room. On the conflict screen they show without
    /// either, since every file there had one.
    pub(super) fn wants_panes(&self, cx: &App) -> bool {
        (self.on_conflict_screen || self.conflicts.has_any())
            && (self.editable(cx) || self.conflicts.whole().is_some())
            && self.panes.can_show()
            && (self.on_conflict_screen
                || CONFLICT_LAYOUT.get_in(self.scope, cx) == ConflictLayout::Panes)
    }

    /// The panes' rows for the document as it is now.
    pub(super) fn pane_rows(&mut self, cx: &App) -> Option<Vec<Row>> {
        let document = self.document.as_ref()?.read(cx);
        self.panes.rows(document, &self.conflicts, cx)
    }

    /// Follows the width this frame laid out, which decides whether there's room for the panes.
    /// The layout changes once the frame is drawn, since a change made while drawing wouldn't
    /// draw the header again.
    pub(super) fn follow_width(this: &WeakEntity<Self>, window: &Window, cx: &App) {
        let Some(editor) = this.upgrade() else {
            return;
        };
        let editor = editor.read(cx);
        let width = editor.list.viewport_bounds().size.width;
        let narrow = width < NARROW.to_pixels(window.rem_size());
        if narrow == editor.panes.narrow {
            return;
        }
        let this = this.clone();
        after_layout(window, move |_, cx| {
            this.update(cx, |this, cx| {
                this.panes.narrow = narrow;
                this.update_rows(cx);
            })
            .ok();
        });
    }

    /// Shows the lines `from` a side crossing into the result, where they land at `to`. Nothing
    /// moves outside the three panes, where a side's lines are already in the file.
    pub(super) fn slide(&mut self, from: ConflictSide, to: Landing, cx: &mut Context<Self>) {
        if !self.shows_panes() {
            return;
        }
        self.panes.slide(from, to, |nth| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PaneRow::SLIDE).await;
                this.update(cx, |this, cx| {
                    if this.panes.land(nth) {
                        cx.notify();
                    }
                })
                .ok();
            })
        });
        cx.notify();
    }

    /// Whose text each pane holds, over the panes.
    pub(super) fn render_pane_heads(&self, window: &Window, cx: &App) -> Option<PaneHeads> {
        let [ours, theirs] = self.panes.names()?;
        let file = self.document.as_ref()?.read(cx).path().file_name()?;
        let heads = PaneHeads::new(ours, file.to_string_lossy().into_owned(), theirs);
        Some(match self.on_conflict_screen {
            true => {
                let typing = self.focus_handle.is_focused(window);
                heads.note("esc-stops-typing", "Esc stops typing", typing)
            }
            false => heads,
        })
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
        let Some((_, [ours, theirs])) = self.panes.row(index) else {
            return center;
        };
        let side = |cell, side| self.render_side(index, cell, side, this, window, cx);
        let panes_row = PaneRow::new(
            side(ours, ConflictSide::Ours),
            center,
            side(theirs, ConflictSide::Theirs),
        );
        let panes_row = match self.panes.in_band(index) {
            Some(band) => self
                .frame(panes_row, band)
                .current(self.conflicts.current() == Some(band.conflict)),
            None => panes_row,
        };
        // A line crossing from a side is drawn over the rows, and the result's own shows once
        // it lands.
        let crossing = self.panes.crossing(index).and_then(|crossing| {
            let text = self.conflicts.unsettled();
            let (nth, from, _) = self.panes.opening()?;
            let line = self.conflict_line(text, crossing.line, from, Look::Plain, window, cx)?;
            let id = ElementId::Name(format!("slide-{nth}-{index}").into());
            Some((id, pane(from), crossing.up(), line))
        });
        panes_row
            .awaits(self.panes.awaits(index))
            .when_some(crossing, |row, (id, from, up, line)| {
                row.crossing(id, from, up, line)
            })
            .into_any_element()
    }

    /// Draws the frame around a conflict where it runs along `row`: over its first row and under
    /// its last, though under the result only once it's settled. Until then a line runs under
    /// what's in the result, where the lines of the side that waits would go.
    fn frame(
        &self,
        row: PaneRow,
        InBand {
            conflict,
            down,
            last,
        }: InBand,
    ) -> PaneRow {
        let outcome = self.conflicts.outcome(conflict);
        let [ours, theirs] = SIDES.map(|side| self.conflicts.answer(conflict, side));
        let edges = |name: &str, shown: [bool; 3]| {
            let panes = [("ours", ours), ("result", outcome), ("theirs", theirs)];
            let mut panes = panes.into_iter().zip(shown).map(|((pane, answer), shown)| {
                let id = format!("edge-{conflict}-{pane}-{name}");
                shown.then(|| ConflictEdge::new(ElementId::Name(id.into()), answer))
            });
            std::array::from_fn(|_| panes.next().flatten())
        };
        let result = match outcome {
            Some(_) => last,
            None => down > 0 && down == self.result_lines(conflict),
        };
        row.edges(
            edges("top", [down == 0; 3]),
            edges("bottom", [last, result, last]),
        )
    }

    /// The control that answers for `side` of the `conflict`th conflict that shows.
    pub(super) fn answer_buttons(
        &self,
        conflict: usize,
        side: ConflictSide,
        this: &WeakEntity<Self>,
        cx: &App,
    ) -> AnswerButtons {
        let this = this.clone();
        let accepted = self.conflicts.answer(conflict, other(side)) == Some(Answer::Accepted);
        let joins =
            accepted && self.conflicts.whole().is_none() && ACCEPTS_ONE.get_in(self.scope, cx);
        side_buttons(conflict, side)
            .answer(self.conflicts.answer(conflict, side))
            .joins(joins)
            .on_answer(move |answer, _, cx| {
                this.update(cx, |this, cx| this.answer(conflict, side, answer, cx))
                    .ok();
            })
    }

    /// What ours or theirs shows on the `index`th row, whose line there is `cell`.
    pub(super) fn render_side(
        &self,
        index: usize,
        cell: SideCell,
        side: ConflictSide,
        this: &WeakEntity<Self>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let whole = self.conflicts.whole();
        if index == 0 && whole.is_none() && self.deleted_side(cx) == Some(side) {
            return self.render_deleted_note(side, cx);
        }
        let Some((Row::Bar { conflict }, _)) = self.panes.row(index) else {
            return self.render_side_cell(index, cell, side, window, cx);
        };
        let answer = self.conflicts.answer(*conflict, side);
        let buttons = self.answer_buttons(*conflict, side, this, cx);
        let did = whole
            .filter(|_| answer.is_none())
            .map(|whole| match whole.deleted() == side {
                true => "Deleted",
                false => "Changed",
            });
        read_only(AnswerBar::new(pane(side), answer, buttons).note(did))
    }

    /// What ours or theirs shows on the `index`th row: its line there, if it has one.
    fn render_side_cell(
        &self,
        index: usize,
        cell: SideCell,
        side: ConflictSide,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let (kind, number, line) = match cell {
            SideCell::Gap => return PaneGap.into_any_element(),
            SideCell::Line(line) => {
                let read = self.side_line(side, line, window, cx);
                (LineKind::Context, Some(line), read)
            }
            SideCell::Conflict(line) => {
                let band = self.panes.in_band(index);
                let dismissed = band.is_some_and(|it| self.conflicts.dismissed(it.conflict, side));
                let look = Look::of(dismissed);
                let text = self.conflicts.unsettled();
                let read = self.conflict_line(text, line, side, look, window, cx);
                (line.kind(dismissed), line.of(side, side), read)
            }
        };
        let number = number.map(|line| line + 1);
        let line = DiffRow::new(kind, number, div().children(line));
        read_only(line.narrow(true).marks(self.marks_rows()))
    }

    /// The result's part of the bar over a conflict.
    pub(super) fn render_result_bar(&self, conflict: usize) -> AnyElement {
        let deletes = self.conflicts.deletes_file();
        let bar = ResultBar::new(self.conflicts.outcome(conflict));
        read_only(bar.note(deletes.then_some("Deletes the file")))
    }

    /// The result's part of a conflict on the `nth` row under the lines the text has there: one of
    /// the side accepted first, as it'll land, until the other has its answer.
    pub(super) fn render_band(
        &self,
        conflict: usize,
        nth: usize,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let waits = self.conflicts.outcome(conflict).is_none();
        let accepted = self.conflicts.accepted(conflict).next().filter(|_| waits);
        let line = accepted.and_then(|side| {
            let line = self.panes.own_line(conflict, side, nth)?;
            let text = self.conflicts.unsettled();
            self.conflict_line(text, line, side, Look::Plain, window, cx)
        });
        match line {
            Some(line) => read_only(result_line(line)),
            None => PaneGap.into_any_element(),
        }
    }
}
