//! A code editor over a document. It shows the document's diff in one of three modes, settles a
//! conflicted file's conflicts side by side, and saves as the save setting says.

mod blame;
mod closed_panes;
mod conflicts;
mod definition;
mod deleted_side;
mod diff_line;
mod display_line;
mod editing;
mod find;
mod given;
mod hover;
mod input;
mod keys;
mod line;
mod lines;
mod menu;
#[cfg(feature = "mocks")]
pub(crate) mod mocks;
mod mouse;
mod own_text;
mod pane_render;
mod pane_view;
mod panes;
mod read_only;
mod render;
mod rows;
mod saving;
mod side_lines;
mod syntax;
#[cfg(test)]
mod tests;
mod vertical;
mod wrap;

use std::{cell::RefCell, ops::Range, rc::Rc};

use blame::BlameColumn;
use components::{SmoothScroll, draw_again};
use conflicts::Conflicts;
use given::Given;
pub(crate) use given::accepted_side;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, ListAlignment, ListOffset, ListState, Pixels,
    Subscription, Task, WeakEntity, Window, px,
};
pub(crate) use hover::{HOVER_DELAY, HoverHost, HoverState, LEAVE_DELAY, Pointed, hang_hover};
use model::{Document, DocumentEvent, LinesStamp, Rope, SyntaxViewport};
use settings::Scope;
use theme::{Dp, dp};

pub use conflicts::{ConflictAnswered, ConflictStep, ConflictsPassed, ConflictsSettled};
pub use definition::OpenDefinition;
pub(crate) use definition::name_at;
pub(crate) use diff_line::{LineStyle, line_rows, request_colors};
pub(crate) use display_line::local_range;
pub(crate) use keys::{Save, bind_keys};
use line::Layouts;
pub(crate) use line::PaintedLines;
#[cfg(feature = "mocks")]
pub(crate) use pane_render::ACCEPTS_ONE;
pub(crate) use pane_render::{declare_settings as declare_conflict_settings, side_buttons};
use pane_view::PaneView;
pub(crate) use render::hang;
pub use rows::Mode;
pub(crate) use rows::{Row, STEP, rows};
pub(crate) use saving::{CATEGORY, declare_settings};
pub(crate) use saving::{SAVE, SaveMode};
use vertical::Goal;
pub(crate) use wrap::{Wrap, code_style, declare_settings as declare_wrap_settings};

use crate::{
    list_splice::splice_changed,
    popover::Popover,
    text_editing::{Caret, SelectedRows, Selection, TextEditing, movement},
};

/// How far past the viewport the list lays out rows, so scrolling doesn't show gaps.
#[expect(
    clippy::disallowed_methods,
    reason = "measured against the viewport in pixels"
)]
const OVERDRAW: Pixels = px(200.);

/// Where the editor was in a document, to show it there again.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    selection: Selection,
    goal: Option<Goal>,
    revealed: Vec<Range<usize>>,
    /// The rows `scroll_top` counts, which another mode lays out differently.
    laid_out_as: Mode,
    scroll_top: ListOffset,
    scroll_x: Pixels,
    /// The answers to its conflicts, and the revision of the text they're for.
    given: (usize, Vec<Given>),
}

pub struct Editor {
    document: Option<Entity<Document>>,
    mode: Mode,
    /// Whether there was nothing to fold around when that was last decided.
    unchanged: bool,
    /// Whether to decide `unchanged` once the diff is in. Typing doesn't ask for that, so it
    /// neither folds nor unfolds the text around the cursor.
    undecided: bool,
    /// Where a [`Place`] was scrolled to, until it's known whether the rows are laid out as they
    /// were there.
    returning: Option<(Mode, ListOffset)>,
    /// Unchanged lines opened from folds in Changes mode, by line.
    revealed: Vec<Range<usize>>,
    /// A conflicted file's conflicts, which show as their sides in the three panes, and inline
    /// outside Plain mode.
    conflicts: Conflicts,
    panes: PaneView,
    /// Whether it's the conflict screen's, where the panes show whatever the layout setting says,
    /// and the answers stay once the file is settled, to take back.
    on_conflict_screen: bool,
    /// Kept under the last line, for what's over the editor there.
    room_below: Dp,
    rows: Vec<Row>,
    /// A syntax completion leaves it unchanged, so it only repaints the rows.
    rows_from: Option<LinesStamp>,
    list: ListState,
    syntax_viewport: SyntaxViewport,
    /// Glides `list` for the wheel.
    scroll: SmoothScroll<ListState>,
    selection: Selection,
    goal: Option<Goal>,
    selecting: bool,
    /// How far the text is scrolled sideways, which it never is while it wraps.
    scroll_x: Pixels,
    /// How the lines wrapped when the editor last drew them, as its settings said then.
    wrap: Option<Wrap>,
    /// Whether the next frame scrolls to show the cursor.
    autoscroll: bool,
    /// The row to show once the list is laid out.
    unshown: Option<Row>,
    layouts: Layouts,
    /// Where the selection was painted last frame.
    selected_rows: Rc<RefCell<SelectedRows>>,
    /// Where the cursor is drawn, on its way to where it is.
    caret: Caret,
    find: Option<find::Find>,
    blame: BlameColumn,
    menu: Popover<menu::CodeMenu>,
    hover: Option<HoverState>,
    /// The word under the pointer while Ctrl is held, which a click goes to the definition of.
    link: Option<Range<usize>>,
    definition: Option<Task<()>>,
    pending_definition: Option<definition::PendingDefinition>,
    /// The project's settings.
    scope: Scope,
    focus_handle: FocusHandle,
    _document: Option<[Subscription; 2]>,
    _release: Subscription,
    _blur: [Subscription; 2],
}

impl Editor {
    pub fn new(scope: Scope, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let blur = cx.on_blur(&focus_handle, window, |this, _, cx| this.auto_save_now(cx));
        let deactivate = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.auto_save_now(cx);
            }
        });
        let list = ListState::new(0, ListAlignment::Top, OVERDRAW);
        Self {
            document: None,
            mode: Mode::default(),
            unchanged: false,
            undecided: false,
            returning: None,
            revealed: Vec::new(),
            conflicts: Conflicts::default(),
            panes: PaneView::default(),
            on_conflict_screen: false,
            room_below: dp(0.),
            rows: Vec::new(),
            rows_from: None,
            scroll: SmoothScroll::of(list.clone()),
            list,
            syntax_viewport: SyntaxViewport::default(),
            selection: Selection::default(),
            goal: None,
            selecting: false,
            scroll_x: Pixels::ZERO,
            wrap: Wrap::of(scope, cx),
            autoscroll: false,
            unshown: None,
            layouts: Layouts::default(),
            selected_rows: Rc::default(),
            caret: Caret::default(),
            find: None,
            blame: BlameColumn::default(),
            menu: Popover::default(),
            hover: None,
            link: None,
            definition: None,
            pending_definition: None,
            scope,
            focus_handle,
            _document: None,
            _release: cx.on_release(Self::release_syntax_viewport),
            _blur: [blur, deactivate],
        }
    }

    pub fn document(&self) -> Option<&Entity<Document>> {
        self.document.as_ref()
    }

    /// Counts the file as not conflicted until [`Self::set_conflicted`] says so. With auto-save,
    /// the document it replaces saves first.
    pub fn set_document(&mut self, document: Option<Entity<Document>>, cx: &mut Context<Self>) {
        self.set_document_at(document, None, cx);
    }

    /// Goes back to `place`, unless the document opened for a definition.
    pub(crate) fn set_document_at(
        &mut self,
        document: Option<Entity<Document>>,
        place: Option<Place>,
        cx: &mut Context<Self>,
    ) {
        if self.document == document {
            return;
        }
        self.auto_save_now(cx);
        self.release_syntax_viewport(cx);
        self.clear_hover(cx);
        self.caret.hide();
        self._document = document.as_ref().map(|document| {
            let observed = cx.observe(document, |this, _, cx| {
                if this.rows_from != this.lines_stamp(cx) {
                    let was = this.laid_out_as();
                    this.update_rows(cx);
                    this.follow_layout(was, cx);
                } else {
                    this.update_blame(cx);
                    cx.notify();
                }
            });
            let edited = cx.subscribe(document, |this, _, event, cx| match event {
                DocumentEvent::Changed(change) => this.text_changed(change, cx),
                DocumentEvent::ReadAgain => this.undecided = true,
                DocumentEvent::Saved { .. } => {}
            });
            [observed, edited]
        });
        let first_change = document.as_ref().map_or(0, |document| {
            let document = document.read(cx);
            let text = document.text();
            let line = document
                .diff()
                .changes
                .first()
                .map_or(0, |change| change.new.start);
            text.line_to_byte(line.min(text.len_lines() - 1))
        });
        let key = document
            .as_ref()
            .map(|document| document.read(cx).key().clone());
        self.document = document;
        self.read_blame(cx);
        let start = key.and_then(|key| self.take_pending_definition(&key, cx));
        self.syntax_viewport = SyntaxViewport::default();
        self.selection = Selection::at(start.unwrap_or(first_change));
        self.link = None;
        self.definition = None;
        self.goal = None;
        self.unchanged = false;
        self.undecided = true;
        self.revealed.clear();
        let revision = (self.document.as_ref()).map_or(0, |it| editing::revision(it.read(cx)));
        let given = place.as_ref().map(|place| place.given.clone());
        self.conflicts = Conflicts::with_given(given.unwrap_or_default(), revision);
        self.panes.forget_sides();
        self.scroll_x = Pixels::ZERO;
        self.rows.clear();
        self.rows_from = None;
        self.scroll.stop();
        self.list.reset(0);
        let place = place.filter(|_| start.is_none());
        if let Some(place) = &place {
            self.return_to(place, cx);
        }
        self.search_text(cx);
        self.reveal_cursor(cx);
        if let Some(place) = place {
            if place.laid_out_as == self.laid_out_as() {
                self.scroll_back(place.scroll_top);
            } else if self.undecided {
                self.returning = Some((place.laid_out_as, place.scroll_top));
            }
        }
    }

    fn scroll_back(&mut self, scroll_top: ListOffset) {
        self.list.scroll_to(scroll_top);
        self.autoscroll = false;
        self.unshown = None;
    }

    /// For [`Self::set_document_at`].
    pub(crate) fn place(&self) -> Place {
        let scrolled = (self.laid_out_as(), self.list.logical_scroll_top());
        let (laid_out_as, scroll_top) = self.returning.unwrap_or(scrolled);
        Place {
            selection: self.selection.clone(),
            goal: self.goal,
            revealed: self.revealed.clone(),
            laid_out_as,
            scroll_top,
            scroll_x: self.scroll_x,
            given: self.conflicts.given(),
        }
    }

    /// Everything but the scroll position, which needs the rows laid out first.
    fn return_to(&mut self, place: &Place, cx: &App) {
        self.selection = place.selection.clone();
        self.clamp_selection(cx);
        self.goal = place.goal;
        self.revealed = place.revealed.clone();
        self.scroll_x = place.scroll_x;
    }

    fn release_syntax_viewport(&mut self, cx: &mut App) {
        if let Some(document) = &self.document {
            document.update(cx, |document, _| {
                document.release_syntax_viewport(&self.syntax_viewport);
            });
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Decides again whether there's anything to fold around, even when it has that mode already.
    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let was = self.laid_out_as();
        self.mode = mode;
        self.undecided = true;
        self.update_rows(cx);
        self.follow_layout(was, cx);
    }

    /// Scrolls back to the place the editor is returning to, or else to the cursor, unless the rows
    /// are still laid out as they `was`.
    fn follow_layout(&mut self, was: Mode, cx: &mut Context<Self>) {
        let returning = match self.undecided {
            true => None,
            false => self.returning.take(),
        };
        let laid_out_as = self.laid_out_as();
        if laid_out_as == was {
            return;
        }
        match returning.filter(|(place, _)| *place == laid_out_as) {
            Some((_, scroll_top)) => self.scroll_back(scroll_top),
            None => {
                // Forgets the row's height, since the list has none yet for new rows above it and
                // would take the cursor to be in view.
                if let Some(row) = self.cursor_row(cx) {
                    self.list.splice(row..row + 1, 1);
                }
                self.reveal_cursor(cx);
            }
        }
    }

    /// A file with nothing to fold around shows whole in Changes mode too.
    fn laid_out_as(&self) -> Mode {
        match self.mode {
            Mode::Changes if self.unchanged => Mode::File,
            mode => mode,
        }
    }

    fn find_unchanged(&mut self, cx: &App) {
        let Some(document) = self.document.as_ref().map(|it| it.read(cx)) else {
            return;
        };
        if self.undecided && document.is_diff_current() {
            self.undecided = false;
            // A settled conflict still shows as its sides, even when it left no change.
            self.unchanged =
                document.diff().changes.is_empty() && self.conflicts.framed().is_empty();
        }
    }

    /// How the file shows: a language server's has no changes to show, so it's always plain.
    fn shown_mode(&self, cx: &App) -> Mode {
        let document = self.document.as_ref().map(|document| document.read(cx));
        match document.and_then(|document| document.key().as_supplied()) {
            Some(_) => Mode::Plain,
            None => self.laid_out_as(),
        }
    }

    fn text<'a>(&self, cx: &'a App) -> Option<&'a Rope> {
        Some(self.document.as_ref()?.read(cx).text())
    }

    fn editable(&self, cx: &App) -> bool {
        self.document
            .as_ref()
            .is_some_and(|document| document.read(cx).is_editable())
    }

    fn clamp_selection(&mut self, cx: &App) {
        if let Some(text) = self.text(cx) {
            self.selection.clamp(text);
        }
    }

    /// Tells the list only which rows changed height.
    fn update_rows(&mut self, cx: &mut Context<Self>) {
        let from = self.lines_stamp(cx);
        let other_lines = self.rows_from != from;
        self.rows_from = from;
        self.find_conflicts(cx);
        self.find_unchanged(cx);
        self.panes.remember_names(self.conflicts.framed());
        self.leave_markers(cx);
        let panes = if self.wants_panes(cx) {
            self.pane_rows(cx)
        } else {
            self.panes.leave();
            None
        };
        let rows = match (panes, &self.document) {
            (Some(rows), _) => rows,
            (None, Some(document)) => {
                let document = document.read(cx);
                let sided = (!self.conflicts.framed().is_empty())
                    .then(|| self.panes.sided(document, &self.conflicts, cx));
                let cursor = document.text().byte_to_line(self.selection.cursor());
                // A file one side deleted shows whole, so its header says why there's no change
                // to fold around.
                let whole = self.deleted_side(cx).map(|_| 0..document.line_count());
                let revealed: Vec<_> = self.revealed.iter().cloned().chain(whole).collect();
                rows(
                    document.diff(),
                    document.line_count(),
                    self.shown_mode(cx),
                    &revealed,
                    Some(cursor),
                    sided.as_ref().map_or(&[], |sided| &sided.conflicts),
                )
            }
            (None, None) => Vec::new(),
        };
        // A wrapped line is as tall as its text makes it, so only the same row keeps its height.
        if self.wrap.is_some() {
            splice_changed(&self.list, &self.rows, &rows, Row::eq);
        } else {
            splice_changed(&self.list, &self.rows, &rows, Row::as_tall_as);
        }
        let other_rows = self.rows != rows;
        self.rows = rows;
        // Moving the cursor comes here too, and seldom changes either.
        if other_lines || other_rows {
            self.find_blame(cx);
        } else {
            self.update_blame(cx);
        }
        // Which removed lines show, and so which of their matches count, follows the rows.
        self.search_removed(cx);
        cx.notify();
    }

    fn lines_stamp(&self, cx: &App) -> Option<LinesStamp> {
        Some(self.document.as_ref()?.read(cx).lines_stamp())
    }

    fn cursor_moved(&mut self, cx: &mut Context<Self>) {
        self.conflicts.forget_step();
        self.mark_typed_in(cx);
        self.clear_hover(cx);
        if let Some(document) = &self.document {
            document.update(cx, |document, _| document.break_undo_group());
        }
        self.reveal_cursor(cx);
    }

    /// A fold never hides the cursor's line.
    fn reveal_cursor(&mut self, cx: &mut Context<Self>) {
        if self.document.is_none() {
            return;
        }
        self.update_rows(cx);
        if let Some(row) = self.cursor_row(cx) {
            self.scroll.stop();
            self.show_row(row);
        }
        self.autoscroll = true;
        self.returning = None;
        cx.notify();
    }

    /// Scrolls no further than it takes to show `row`. The list can't tell how far that is until it
    /// has laid `row` out, so `row` goes to the top if it's still too far down after a layout.
    fn show_row(&mut self, row: usize) {
        let above = row <= self.list.logical_scroll_top().item_ix;
        if above || self.list.bounds_for_item(row).is_some() {
            self.unshown = None;
            self.list.scroll_to_reveal_item(row);
        } else {
            self.unshown = Some(self.rows[row].clone());
        }
    }

    /// Runs once the list is laid out.
    fn show_unshown(this: &WeakEntity<Self>, window: &Window, cx: &mut App) {
        this.update(cx, |this, cx| {
            let Some(unshown) = this.unshown.take() else {
                return;
            };
            let row =
                (this.rows.iter().position(|row| *row == unshown)).or_else(|| this.cursor_row(cx));
            let before = this.list.logical_scroll_top();
            match row {
                Some(row) if this.list.bounds_for_item(row).is_some() => {
                    this.list.scroll_to_reveal_item(row);
                }
                Some(row) => this.list.scroll_to(ListOffset {
                    item_ix: row,
                    offset_in_item: Pixels::ZERO,
                }),
                None => {}
            }
            if this.list.logical_scroll_top() != before {
                draw_again(window);
            }
        })
        .ok();
    }

    fn cursor_row(&self, cx: &App) -> Option<usize> {
        let line = self.text(cx)?.byte_to_line(self.selection.cursor());
        self.row_of(line)
    }

    fn row_of(&self, line: usize) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.text_line() == Some(line))
    }

    fn reveal(&mut self, lines: Range<usize>, cx: &mut Context<Self>) {
        self.revealed.push(lines);
        self.update_rows(cx);
    }
}

impl TextEditing for Editor {
    fn rope(&self, cx: &App) -> Option<Rope> {
        self.text(cx).cloned()
    }

    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn move_cursor(
        &mut self,
        offset: usize,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selection
            .move_cursor(self.past_blank(offset, cx), select);
        self.goal = None;
        window.notify_text_selection_changed(&self.focus_handle);
        self.cursor_moved(cx);
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(len) = self.text(cx).map(Rope::len_bytes) else {
            return;
        };
        self.selection.select(0..len);
        self.goal = None;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    /// On a wrapped line, the edge of the cursor's row first, then the line's.
    fn line_edge(&self, text: &Rope, offset: usize, end: bool, window: &Window, cx: &App) -> usize {
        if self.on_blank(cx) {
            return offset;
        }
        let line_edge = |offset| {
            if end {
                movement::end(text, offset)
            } else {
                movement::home(text, offset)
            }
        };
        let Some(wrapped) = self.wrapped(text.byte_to_line(offset), window, cx) else {
            return line_edge(offset);
        };
        let (row, _) = wrapped.position(offset);
        let row_edge = match end {
            true if row + 1 < wrapped.rows.count() => wrapped.row_end(row),
            false if row > 0 => wrapped.offset_at(row, Pixels::ZERO),
            _ => return line_edge(offset),
        };
        if row_edge == offset {
            line_edge(offset)
        } else {
            row_edge
        }
    }

    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.insert(range, text, cx);
    }
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
