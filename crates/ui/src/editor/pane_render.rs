//! How the editor shows a conflicted file in three panes: the setting that picks them, when they
//! show, and what each of the result's rows draws beside it.

use components::{
    Answer, AnswerButtons, DiffRow, IconName, LineKind, Pane, PaneGap, PaneHeads, PaneLine,
    PaneRow, Unresolved,
};
use gpui::{
    AnyElement, App, Context, ElementId, SharedString, WeakEntity, Window, div, prelude::*,
};
use model::{ConflictDocuments, ConflictSide};
use serde::{Deserialize, Serialize};
use settings::{AnySetting, Choice, Control, Page, Setting, Settings};

use super::{
    CATEGORY, Editor, pane_view::Landing, panes::SideCell, read_only::Look, rows::Row,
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

pub(crate) fn declare_settings(cx: &mut App) {
    let settings: [&'static dyn AnySetting; 1] = [&CONFLICT_LAYOUT];
    Settings::declare(Page::new(&CATEGORY, "Conflicts"), settings, cx);
}

/// The pane `side` shows in.
fn pane(side: ConflictSide) -> Pane {
    match side {
        ConflictSide::Theirs => Pane::Theirs,
        _ => Pane::Ours,
    }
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

    /// Lays the conflicts out again after the layout setting changed.
    pub fn conflict_layout_changed(&mut self, cx: &mut Context<Self>) {
        self.update_rows(cx);
        self.reveal_cursor(cx);
    }

    /// Whether the three panes should show: the file is conflicted, its sides are read, the
    /// setting asks for panes and there's room for them.
    pub(super) fn wants_panes(&self, cx: &App) -> bool {
        self.conflicts.conflicted()
            && self.editable(cx)
            && self.panes.can_show()
            && CONFLICT_LAYOUT.get_in(self.scope, cx) == ConflictLayout::Panes
    }

    /// The panes' rows for the document as it is now.
    pub(super) fn pane_rows(&mut self, cx: &App) -> Option<Vec<Row>> {
        let document = self.document.as_ref()?.read(cx);
        self.panes.rows(document, self.conflicts.all(), cx)
    }

    /// Follows the editor's width, read from the last frame, which decides whether there's room
    /// for the panes.
    pub(super) fn follow_width(&mut self, window: &Window, cx: &mut Context<Self>) {
        let width = self.list.viewport_bounds().size.width;
        if self.panes.follow_width(width, window.rem_size()) {
            self.update_rows(cx);
        }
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
    pub(super) fn render_pane_heads(&self, cx: &App) -> Option<PaneHeads> {
        let [ours, theirs] = self.panes.names()?;
        let file = self.document.as_ref()?.read(cx).path().file_name()?;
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
        let Some((row, [ours, theirs])) = self.panes.row(index) else {
            return center;
        };
        let band = match row {
            Row::Band { conflict, nth } => Some((*conflict, *nth)),
            _ => None,
        };
        let deleted = self.deleted_side(cx);
        let side = |cell, side| {
            if deleted == Some(side) && index == 0 {
                self.render_deleted_note(side, cx)
            } else {
                self.render_side_cell(cell, side, band, this, window, cx)
            }
        };
        let panes_row = PaneRow::new(
            side(ours, ConflictSide::Ours),
            center,
            side(theirs, ConflictSide::Theirs),
        );
        // A conflict's band is edged above its first row and under its last.
        let panes_row = match band {
            Some((_, nth)) => panes_row.band(nth == 0, self.panes.ends_band(index)),
            None => panes_row,
        };
        // A line crossing from a side is drawn over the row, and the result's own shows once
        // it lands.
        let awaits = self.panes.awaits(row, self.conflicts.all());
        let crossing = self.panes.crossing(index, self.conflicts.all());
        let crossing = crossing.and_then(|crossing| {
            let line = self.conflict_line(crossing.line, crossing.from, Look::Plain, window, cx)?;
            let id = ElementId::Name(format!("slide-{}-{index}", crossing.slide).into());
            Some((id, pane(crossing.from), crossing.rise, line))
        });
        panes_row
            .awaits(awaits)
            .when_some(crossing, |row, (id, from, rise, line)| {
                row.crossing(id, from, rise, line)
            })
            .into_any_element()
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
        let answer = band.and_then(|(conflict, _)| self.conflicts.answer(conflict, side));
        let line = match cell {
            SideCell::Gap => return PaneGap.into_any_element(),
            SideCell::Line(line) => {
                let read = self.side_line(side, line, window, cx);
                let read = div().children(read);
                PaneLine::new(pane(side), LineKind::Context, Some(line + 1), read)
            }
            SideCell::Conflict(line) => {
                let dismissed = answer == Some(Answer::Dismissed);
                let look = if dismissed {
                    Look::Dismissed
                } else {
                    Look::Marked
                };
                let read = self.conflict_line(line, side, look, window, cx);
                let number = line.of(side, side).map(|line| line + 1);
                PaneLine::new(
                    pane(side),
                    line.kind(dismissed),
                    number,
                    div().children(read),
                )
            }
        };
        let line = line.marks(self.marks_rows());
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
        line.when_some(answers, PaneLine::answers)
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
        let accepted = SIDES
            .into_iter()
            .find(|side| self.conflicts.answer(conflict, *side) == Some(Answer::Accepted));
        let line = accepted.and_then(|side| {
            let line = self.panes.own_line(conflict, side, nth)?;
            self.conflict_line(line, side, Look::Plain, window, cx)
        });
        let content = match line {
            Some(line) => line.into_any_element(),
            None if nth == 0 && accepted.is_none() => Unresolved.into_any_element(),
            None => div().into_any_element(),
        };
        DiffRow::new(LineKind::Conflict, None, content)
            .narrow(true)
            .grow(true)
            .into_any_element()
    }
}
