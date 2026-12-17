//! A code editor over a document: it shows the document's diff in one of three modes, edits it
//! from the keyboard, mouse and input method, settles a conflicted file's conflicts side by side,
//! and saves as the save setting says.

mod conflicts;
mod definition;
mod deleted_side;
mod display_line;
mod find;
mod hover;
mod input;
mod keys;
mod line;
mod lines;
#[cfg(feature = "mocks")]
pub(crate) mod mocks;
mod pane_render;
mod pane_view;
mod panes;
mod render;
mod rows;
mod saving;
mod syntax;
mod wrap;

use std::ops::Range;

use conflicts::Conflicts;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, ListAlignment, ListOffset, ListState,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Refineable, ScrollEvent,
    Subscription, Task, TextStyleRefinement, Window, px,
};
use hover::{HOVER_DELAY, HoverState};
use model::{Document, DocumentEvent, LinesStamp, Rope, SyntaxViewport};
use settings::Scope;
use theme::{ActiveTheme, WindowTheme};

pub use conflicts::{ConflictStep, ConflictsPassed, NextConflict, PreviousConflict};
pub use definition::OpenDefinition;
pub(crate) use keys::bind_keys;
use keys::*;
use line::Layouts;
pub use pane_render::ConflictLayout;
pub(crate) use pane_render::{CONFLICT_LAYOUT, declare_settings as declare_conflict_settings};
use pane_view::PaneView;
pub use rows::Mode;
use rows::{Row, rows};
use saving::AUTO_SAVE_DELAY;
pub(crate) use saving::{CATEGORY, declare_settings};
#[cfg(any(test, feature = "mocks"))]
pub(crate) use saving::{SAVE, SaveMode};
pub(crate) use wrap::declare_settings as declare_wrap_settings;
use wrap::{Wrap, WrapIndent, WrappedLine};

use crate::{
    list_splice::splice_changed,
    smooth_scroll::SmoothScroll,
    text_editing::{Selection, TextEditing, movement},
};

/// What Up and Down aim for, kept across shorter lines.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Goal {
    /// A character column, on lines that don't wrap.
    Column(usize),
    /// A distance from the text's left edge, on lines that wrap.
    X(Pixels),
}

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
    mode: Mode,
    scroll_top: ListOffset,
    scroll_x: Pixels,
}

pub struct Editor {
    document: Option<Entity<Document>>,
    mode: Mode,
    /// Unchanged lines opened from folds in Changes mode, by line.
    revealed: Vec<Range<usize>>,
    /// A conflicted file's conflicts, which show as their sides outside Plain mode.
    conflicts: Conflicts,
    panes: PaneView,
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
    layouts: Layouts,
    find: Option<find::Find>,
    /// What the pointer rests on, for the hover card.
    hover: Option<HoverState>,
    /// The word under the pointer while Ctrl is held, which a click goes to the definition of.
    link: Option<Range<usize>>,
    /// Asking the server where a symbol is defined.
    definition: Option<Task<()>>,
    pending_definition: Option<definition::PendingDefinition>,
    /// The settings it reads, its project's.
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
            revealed: Vec::new(),
            conflicts: Conflicts::default(),
            panes: PaneView::default(),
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
            layouts: Layouts::default(),
            find: None,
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

    /// Shows `document` with the cursor on its first change, as a file that isn't conflicted
    /// until [`Self::set_conflicted`] says so. With auto-save, the document it replaces saves
    /// first.
    pub fn set_document(&mut self, document: Option<Entity<Document>>, cx: &mut Context<Self>) {
        self.set_document_at(document, None, cx);
    }

    /// [`Self::set_document`], back at `place` unless it opened for a definition.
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
        self._document = document.as_ref().map(|document| {
            let observed = cx.observe(document, |this, _, cx| {
                this.clamp_selection(cx);
                this.follow_text_under_hover(cx);
                if this.rows_from != this.lines_stamp(cx) {
                    this.update_rows(cx);
                } else {
                    cx.notify();
                }
            });
            let edited = cx.subscribe(document, |this, _, event, cx| {
                if let DocumentEvent::Changed(change) = event {
                    for edit in &change.edits {
                        this.conflicts.follow(&edit.old, &edit.new);
                    }
                    // A search leaves out what a conflict hides, as the text now has it.
                    this.find_conflicts(cx);
                    this.search(cx);
                }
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
        let start = key.and_then(|key| self.take_pending_definition(&key, cx));
        self.syntax_viewport = SyntaxViewport::default();
        self.selection = Selection::at(start.unwrap_or(first_change));
        self.link = None;
        self.definition = None;
        self.goal = None;
        self.revealed.clear();
        self.conflicts = Conflicts::default();
        self.panes.forget_sides();
        self.scroll_x = Pixels::ZERO;
        self.rows.clear();
        self.rows_from = None;
        self.scroll.stop();
        self.list.reset(0);
        match place.filter(|_| start.is_none()) {
            Some(place) => self.return_to(place, cx),
            None => {
                self.search(cx);
                self.reveal_cursor(cx);
            }
        }
    }

    /// Where the editor is in its document, for [`Self::set_document_at`].
    pub(crate) fn place(&self) -> Place {
        Place {
            selection: self.selection.clone(),
            goal: self.goal,
            revealed: self.revealed.clone(),
            mode: self.mode,
            scroll_top: self.list.logical_scroll_top(),
            scroll_x: self.scroll_x,
        }
    }

    /// Puts the cursor, the lines opened from folds and the scroll back where `place` had them,
    /// or scrolls to the cursor when the mode changed since.
    fn return_to(&mut self, place: Place, cx: &mut Context<Self>) {
        self.selection = place.selection;
        self.clamp_selection(cx);
        self.goal = place.goal;
        self.revealed = place.revealed;
        self.scroll_x = place.scroll_x;
        self.search(cx);
        if place.mode != self.mode {
            return self.reveal_cursor(cx);
        }
        self.update_rows(cx);
        self.list.scroll_to(place.scroll_top);
        self.autoscroll = false;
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

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.update_rows(cx);
        self.reveal_cursor(cx);
    }

    /// Types `text` at `offset`, as clicking there and typing would.
    #[cfg(feature = "mocks")]
    pub fn type_at(&mut self, offset: usize, text: &str, cx: &mut Context<Self>) {
        self.insert(Some(offset..offset), text, cx);
    }

    /// Shows the hover card for the text at `offset` at once, as resting the pointer there
    /// would, with the card's left edge `x` from the editor's.
    #[cfg(any(test, feature = "mocks"))]
    pub fn hover(&mut self, offset: usize, x: Pixels, cx: &mut Context<Self>) {
        self.hover_offset(offset, x, 0, std::time::Duration::ZERO, cx);
    }

    fn text<'a>(&self, cx: &'a App) -> Option<&'a Rope> {
        Some(self.document.as_ref()?.read(cx).text())
    }

    fn editable(&self, cx: &App) -> bool {
        self.document
            .as_ref()
            .is_some_and(|document| document.read(cx).is_editable())
    }

    /// Keeps the selection inside the text and between characters, for when the text changed
    /// without the editor, as reloading does.
    fn clamp_selection(&mut self, cx: &App) {
        if let Some(text) = self.text(cx) {
            self.selection.clamp(text);
        }
    }

    /// Rebuilds the rows from the document and tells the list which ones changed height.
    fn update_rows(&mut self, cx: &mut Context<Self>) {
        self.rows_from = self.lines_stamp(cx);
        self.find_conflicts(cx);
        self.panes.remember_names(self.conflicts.all());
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
                let cursor = document.text().byte_to_line(self.selection.cursor());
                // A file one side deleted shows whole, so its header says why there's no change
                // to fold around.
                let whole = self.deleted_side(cx).map(|_| 0..document.line_count());
                let revealed: Vec<_> = self.revealed.iter().cloned().chain(whole).collect();
                rows(
                    document.diff(),
                    document.line_count(),
                    self.mode,
                    &revealed,
                    Some(cursor),
                    self.conflicts.all(),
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
        self.rows = rows;
        // Which removed lines show, and so which of their matches count, follows the rows.
        self.search_removed(cx);
        cx.notify();
    }

    fn lines_stamp(&self, cx: &App) -> Option<LinesStamp> {
        Some(self.document.as_ref()?.read(cx).lines_stamp())
    }

    fn cursor_moved(&mut self, cx: &mut Context<Self>) {
        self.conflicts.forget_step();
        self.clear_hover(cx);
        if let Some(document) = &self.document {
            document.update(cx, |document, _| document.break_undo_group());
        }
        self.reveal_cursor(cx);
    }

    /// Shows the cursor's line, which a fold never hides, then scrolls to it.
    fn reveal_cursor(&mut self, cx: &mut Context<Self>) {
        let Some(line) = self
            .text(cx)
            .map(|text| text.byte_to_line(self.selection.cursor()))
        else {
            return;
        };
        self.update_rows(cx);
        if let Some(row) = self.row_of(line) {
            self.scroll.stop();
            self.list.scroll_to_reveal_item(row);
        }
        self.autoscroll = true;
        cx.notify();
    }

    fn row_of(&self, line: usize) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| row.text_line() == Some(line))
    }

    pub(super) fn set_scroll_x(&mut self, scroll_x: Pixels, cx: &mut Context<Self>) {
        self.autoscroll = false;
        if self.scroll_x != scroll_x {
            self.scroll_x = scroll_x;
            cx.notify();
        }
    }

    /// The offset `rows` text rows away from the cursor, aiming for the goal column, or for the
    /// goal's distance from the left edge on rows that wrap.
    fn vertical(&mut self, rows: isize, window: &Window, cx: &App) -> Option<usize> {
        let text = self.text(cx)?;
        let cursor = self.selection.cursor();
        let line = text.byte_to_line(cursor);
        let lines: Vec<usize> = self.rows.iter().filter_map(Row::text_line).collect();
        let mut here = lines.iter().position(|&shown| shown == line)?;
        if let Some(mut wrapped) = self.wrapped(line, window, cx) {
            let (mut row, x) = wrapped.position(cursor);
            let x = match self.goal {
                Some(Goal::X(goal)) => goal,
                _ => x,
            };
            self.goal = Some(Goal::X(x));
            for _ in 0..rows.unsigned_abs() {
                if rows > 0 && row + 1 < wrapped.rows.count() {
                    row += 1;
                } else if rows < 0 && row > 0 {
                    row -= 1;
                } else {
                    let next = here.checked_add_signed(rows.signum());
                    let Some((at, &line)) = next.and_then(|at| Some((at, lines.get(at)?))) else {
                        return Some(if rows > 0 { text.len_bytes() } else { 0 });
                    };
                    here = at;
                    wrapped = self.wrapped(line, window, cx)?;
                    row = if rows > 0 {
                        0
                    } else {
                        wrapped.rows.count() - 1
                    };
                }
            }
            return Some(wrapped.offset_at(row, x));
        }
        let column = match self.goal {
            Some(Goal::Column(column)) => column,
            _ => movement::column(text, cursor),
        };
        self.goal = Some(Goal::Column(column));
        let target = here as isize + rows;
        if target < 0 {
            return Some(0);
        }
        match lines.get(target as usize) {
            Some(&line) => Some(movement::at_column(text, line, column)),
            None => Some(text.len_bytes()),
        }
    }

    /// Takes up a change to the wrap settings, which changes every line's height.
    fn follow_wrap(&mut self, cx: &App) {
        let wrap = Wrap::of(self.scope, cx);
        if wrap != self.wrap {
            self.wrap = wrap;
            self.scroll_x = Pixels::ZERO;
            self.list.remeasure();
        }
    }

    /// Where the rows after a wrapped line's first start, while lines wrap.
    fn wrap_indent(&self) -> Option<WrapIndent> {
        self.wrap.map(|wrap| wrap.indent)
    }

    /// Whether the gutter marks the rows after a wrapped line's first.
    fn marks_rows(&self) -> bool {
        self.wrap.is_some_and(|wrap| wrap.marks)
    }

    /// Line `line` of the text, laid out on rows as the editor draws it while lines wrap. `None`
    /// while they don't, or before the editor has drawn a line to take the width from. Every run
    /// of a drawn line has the same font, so one run of it shapes the line as it's drawn.
    fn wrapped(&self, line: usize, window: &Window, cx: &App) -> Option<WrappedLine> {
        let wrap = self.wrap?;
        let width = self.layouts.borrow().first()?.bounds.size.width;
        let document = self.document.as_ref()?.read(cx);
        let theme = cx.theme();
        let code = cx.density().code;
        let mut style = window.text_style();
        style.refine(&TextStyleRefinement {
            font_family: Some(theme.fonts.code.clone()),
            font_size: Some(code.size.into()),
            font_weight: Some(code.weight),
            line_height: Some(code.line_height.into()),
            ..TextStyleRefinement::default()
        });
        let (start, text) = movement::line(document.text(), line);
        let base = style.to_run(text.len());
        let hints = render::hints(
            document,
            &self.syntax_viewport,
            start,
            &text,
            &base,
            &theme.colors,
        );
        let display = display_line::DisplayLine::compose(start, text, vec![base], &hints);
        Some(line::wrapped_line(
            display.into(),
            Some((wrap.indent, width)),
            &style,
            window,
        ))
    }

    fn move_vertically(
        &mut self,
        rows: isize,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let goal = self.goal;
        let Some(offset) = self.vertical(rows, window, cx) else {
            return;
        };
        let goal = self.goal.or(goal);
        self.move_cursor(offset, select, window, cx);
        self.goal = goal;
    }

    /// Text rows that fit in the viewport, for Page Up and Page Down.
    fn page(&self, window: &Window, cx: &App) -> isize {
        let height = self.list.viewport_bounds().size.height;
        let line_height = window
            .density(cx)
            .code
            .line_height
            .to_pixels(window.rem_size());
        ((height / line_height) as isize - 1).max(1)
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(-1, false, window, cx);
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(1, false, window, cx);
    }

    fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(-1, true, window, cx);
    }

    fn select_down(&mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(1, true, window, cx);
    }

    fn top(&mut self, _: &Top, window: &mut Window, cx: &mut Context<Self>) {
        self.move_cursor(0, false, window, cx);
    }

    fn bottom(&mut self, _: &Bottom, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(len) = self.text(cx).map(Rope::len_bytes) {
            self.move_cursor(len, false, window, cx);
        }
    }

    fn page_up(&mut self, _: &PageUp, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(-self.page(window, cx), false, window, cx);
    }

    fn page_down(&mut self, _: &PageDown, window: &mut Window, cx: &mut Context<Self>) {
        self.move_vertically(self.page(window, cx), false, window, cx);
    }

    /// Puts the cursor at the start of `line`, counted from zero, or of the last line when the
    /// file has fewer, and scrolls to it.
    pub fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let line = line.min(text.len_lines().saturating_sub(1));
        self.move_cursor(text.line_to_byte(line), false, window, cx);
    }

    /// Replaces the selection, or the bytes in `range`, with `text`, and puts the cursor after
    /// it. Does nothing in a read-only document, or where it would reach into a conflict's
    /// marker line.
    fn insert(&mut self, range: Option<Range<usize>>, text: &str, cx: &mut Context<Self>) {
        let range = self.selection.replaced(range);
        if self.editable(cx) && !self.reaches_marker(&range, cx) {
            self.edit(range, text, cx);
        }
    }

    /// Replaces the bytes in `range` with `text` and puts the cursor after it.
    fn edit(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        let Some(document) = self.document.clone() else {
            return;
        };
        self.clear_hover(cx);
        self.conflicts.forget_step();
        self.panes.stop_sliding();
        let lines = document.read(cx).text();
        let first = lines.byte_to_line(range.start);
        let removed = lines.byte_to_line(range.end) - first;
        self.shift_revealed(first, removed, text.matches('\n').count());
        let auto_saves = self.auto_saves(cx);
        document.update(cx, |document, cx| {
            document.edit(range.clone(), text, cx);
            if auto_saves {
                document.save_after(AUTO_SAVE_DELAY, cx);
            }
        });
        self.selection = Selection::at(range.start + text.len());
        self.goal = None;
        self.reveal_cursor(cx);
    }

    /// Moves the revealed lines below line `first` along, after an edit there that replaced
    /// `removed` line breaks with `added`, so they stay on the same text.
    fn shift_revealed(&mut self, first: usize, removed: usize, added: usize) {
        let shift = |line: usize| {
            if line <= first {
                line
            } else {
                (line + added).saturating_sub(removed).max(first + 1)
            }
        };
        for range in &mut self.revealed {
            *range = shift(range.start)..shift(range.end);
        }
        self.revealed.retain(|range| !range.is_empty());
    }

    /// Starts a new line with the current line's indentation and line ending.
    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let index = text.byte_to_line(self.selection.range.start);
        let (_, line) = movement::line(text, index);
        let indent = &line[..line.len() - line.trim_start().len()];
        let ending = if text.line(index).to_string().ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        self.insert(None, &format!("{ending}{indent}"), cx);
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        self.history(Document::undo, window, cx);
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        self.history(Document::redo, window, cx);
    }

    fn history(
        &mut self,
        step: fn(&mut Document, &mut Context<Document>) -> Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.document.clone() else {
            return;
        };
        let auto_saves = self.auto_saves(cx);
        let cursor = document.update(cx, |document, cx| {
            let cursor = step(document, cx);
            if cursor.is_some() && auto_saves {
                document.save_after(AUTO_SAVE_DELAY, cx);
            }
            cursor
        });
        if let Some(cursor) = cursor {
            self.move_cursor(cursor, false, window, cx);
        }
    }

    /// Shows lines hidden in a fold.
    fn reveal(&mut self, lines: Range<usize>, cx: &mut Context<Self>) {
        self.revealed.push(lines);
        self.update_rows(cx);
    }

    /// The text offset under `position`, from where lines were painted last frame.
    fn offset_at(&self, position: Point<Pixels>) -> Option<usize> {
        let layouts = self.layouts.borrow();
        let layout = layouts
            .iter()
            .find(|layout| position.y < layout.bounds.bottom())
            .or(layouts.last())?;
        Some(layout.offset_at(position, self.scroll_x))
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        self.clear_hover(cx);
        if self.link.is_some()
            && event.modifiers.secondary(cx)
            && let Some(offset) = self.source_under(event.position)
        {
            self.go_to_definition(offset, window, cx);
            return;
        }
        let Some(offset) = self.offset_at(event.position) else {
            return;
        };
        self.selecting = true;
        if event.click_count == 2
            && !event.modifiers.shift
            && let Some(text) = self.text(cx)
        {
            let start = movement::previous_word(text, movement::next(text, offset));
            let end = movement::next_word(text, start);
            self.selection.select(start..end);
            self.goal = None;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        } else {
            self.move_cursor(offset, event.modifiers.shift, window, cx);
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selecting {
            if let Some(offset) = self.offset_at(event.position) {
                self.move_cursor(offset, true, window, cx);
            }
            return;
        }
        if event.pressed_button.is_some() {
            return;
        }
        self.update_link(event.position, &event.modifiers, cx);
        let Some(offset) = self.source_under(event.position) else {
            self.leave_text(cx);
            return;
        };
        if self.keep_hover(offset) {
            return;
        }
        self.clear_hover(cx);
        let x = event.position.x - self.list.viewport_bounds().left();
        let row = self
            .layouts
            .borrow()
            .iter()
            .find(|layout| layout.bounds.contains(&event.position))
            .map_or(0, |layout| layout.row_of(offset));
        self.hover_offset(offset, x, row, HOVER_DELAY, cx);
    }

    /// The source character under `position`, from where lines were painted last frame.
    fn source_under(&self, position: Point<Pixels>) -> Option<usize> {
        let layouts = self.layouts.borrow();
        let layout = layouts
            .iter()
            .find(|layout| layout.bounds.contains(&position))?;
        layout.source_under(position, self.scroll_x)
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    /// Scrolls the text sideways, unless it wraps. The wheel layer glides it up and down.
    fn on_scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_hover(cx);
        if self.wrap.is_some() {
            return;
        }
        let line_height = window
            .density(cx)
            .code
            .line_height
            .to_pixels(window.rem_size());
        let delta = event.delta.pixel_delta(line_height);
        let sideways = if event.modifiers.shift && delta.x == Pixels::ZERO {
            delta.y
        } else {
            delta.x
        };
        if sideways != Pixels::ZERO {
            self.set_scroll_x((self.scroll_x - sideways).max(Pixels::ZERO), cx);
        }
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
        self.selection.move_cursor(offset, select);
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

#[cfg(test)]
mod tests {
    use std::{path::Path, sync::Arc};

    use components::Answer;
    use gpui::{
        AppContext as _, EntityInputHandler, Modifiers, MouseButton, TestAppContext,
        VisualTestContext, point,
    };
    use model::{
        ConflictSide, DocumentSide, FileKey, GitBackend, Projects, Source, TokenRole, Version,
        fixtures::{
            self, CONFLICTED_SAMPLE, FakeGit, FakeLanguageServers, HARBOR_ROOT, LANGUAGE_SAMPLE,
            SYNTAX_SAMPLE, TARKKA_ROOT,
        },
    };

    use theme::ActiveTheme;

    use super::*;
    use crate::test_support::{secondary, word};

    const PATH: &str = "crates/theme/src/colors.rs";

    /// An editor in a window, focused, on tarkka's sample file at `path` from `source`, with the
    /// cursor at its start.
    async fn editor_on<'a>(
        source: Source,
        path: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Editor>, Arc<FakeGit>, &'a mut VisualTestContext) {
        editor_in(TARKKA_ROOT, source, path, cx).await
    }

    /// [`editor_on`] a sample file of the repository at `root`.
    async fn editor_in<'a>(
        root: &str,
        source: Source,
        path: &str,
        cx: &'a mut TestAppContext,
    ) -> (Entity<Editor>, Arc<FakeGit>, &'a mut VisualTestContext) {
        crate::test_support::init(cx);
        let git = Arc::new(FakeGit::default());
        let projects = cx.new(|cx| {
            let mut projects = fixtures::trusting(git.clone());
            projects.set_language_servers(Arc::new(FakeLanguageServers), cx);
            projects
        });
        let key = FileKey {
            source,
            path: path.into(),
        };
        let open = projects.update(cx, |projects, cx| {
            projects.open_document(root.into(), key.clone(), cx)
        });
        let document = open.await.document().cloned();
        let (editor, cx) =
            cx.add_window_view(|window, cx| Editor::new(Scope::Everywhere, window, cx));
        editor.update_in(cx, |editor, window, cx| {
            editor.set_document(document, cx);
            editor.move_cursor(0, false, window, cx);
            window.focus(&editor.focus_handle, cx);
        });
        cx.run_until_parked();
        (editor, git, cx)
    }

    /// [`editor_on`] the uncommitted colors file.
    async fn editor(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, Arc<FakeGit>, &mut VisualTestContext) {
        editor_on(Source::Uncommitted, PATH, cx).await
    }

    fn text(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> String {
        editor.read_with(cx, |editor, cx| editor.text(cx).unwrap().to_string())
    }

    fn on_disk(git: &FakeGit) -> String {
        match git
            .read_file(Path::new(TARKKA_ROOT), Path::new(PATH))
            .unwrap()
        {
            Version::Text(text) => text,
            version => panic!("expected text, found {version:?}"),
        }
    }

    #[gpui::test]
    async fn typing_saves_a_second_after_it_stops(cx: &mut TestAppContext) {
        let (editor, git, cx) = editor(cx).await;
        cx.simulate_input("abc");
        assert!(text(&editor, cx).starts_with("abc"));
        cx.executor().advance_clock(AUTO_SAVE_DELAY / 2);
        cx.run_until_parked();
        assert!(!on_disk(&git).starts_with("abc"));
        cx.executor().advance_clock(AUTO_SAVE_DELAY);
        cx.run_until_parked();
        assert!(on_disk(&git).starts_with("abc"));
    }

    #[gpui::test]
    async fn a_document_shown_again_at_its_place_has_its_cursor_and_scroll_back(
        cx: &mut TestAppContext,
    ) {
        let (editor, _, cx) = editor(cx).await;
        editor.update_in(cx, |editor, _, cx| editor.set_mode(Mode::Plain, cx));
        cx.simulate_keystrokes("down down end");
        editor.update_in(cx, |editor, _, cx| {
            editor.list.scroll_to(ListOffset {
                item_ix: 20,
                offset_in_item: Pixels::ZERO,
            });
            cx.notify();
        });
        cx.run_until_parked();
        let (document, place) =
            editor.read_with(cx, |editor, _| (editor.document.clone(), editor.place()));
        editor.update_in(cx, |editor, _, cx| {
            editor.set_document(None, cx);
            editor.set_document_at(document, Some(place.clone()), cx);
        });
        cx.run_until_parked();
        assert_eq!(editor.read_with(cx, |editor, _| editor.place()), place);
    }

    #[gpui::test]
    async fn manual_save_waits_for_the_shortcut(cx: &mut TestAppContext) {
        let (editor, git, cx) = editor(cx).await;
        cx.update(|_, cx| SAVE.set(SaveMode::Manual, cx));
        cx.simulate_input("x");
        cx.executor().advance_clock(AUTO_SAVE_DELAY * 3);
        cx.run_until_parked();
        assert!(!on_disk(&git).starts_with('x'));
        editor.update_in(cx, |editor, window, cx| editor.save(&Save, window, cx));
        cx.run_until_parked();
        assert!(on_disk(&git).starts_with('x'));
    }

    #[gpui::test]
    async fn a_new_line_keeps_the_indentation(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        cx.simulate_keystrokes("end enter");
        cx.simulate_input("next");
        let text = text(&editor, cx);
        assert_eq!(text.lines().nth(1), Some("    next"));
    }

    #[gpui::test]
    async fn a_new_line_in_a_crlf_file_ends_with_crlf(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        cx.simulate_input("first\r\n");
        cx.simulate_keystrokes("up end enter");
        assert!(text(&editor, cx).starts_with("first\r\n\r\n"));
    }

    /// Replaces the editor's text with `text`, as selecting everything and typing it does.
    fn retype(text: &str, cx: &mut VisualTestContext) {
        cx.simulate_keystrokes(&secondary("a"));
        cx.simulate_input(text);
    }

    #[gpui::test]
    async fn shift_tab_outdents_the_selected_lines_as_one_undo_step(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        let original = "    one\n        two\nthree\n    four";
        retype(original, cx);
        // Selects the second and third lines, up to the fourth's start.
        cx.simulate_keystrokes(&secondary("home"));
        cx.simulate_keystrokes("down shift-down shift-down shift-tab");
        assert_eq!(text(&editor, cx), "    one\n    two\nthree\n    four");
        editor.read_with(cx, |editor, _| assert_eq!(editor.selection.range, 8..22));

        editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
        assert_eq!(text(&editor, cx), original);
    }

    #[gpui::test]
    async fn shift_tab_keeps_the_cursor_on_its_text(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        retype("        one", cx);
        cx.simulate_keystrokes("left shift-tab");
        assert_eq!(text(&editor, cx), "    one");
        cx.simulate_input("X");
        assert_eq!(text(&editor, cx), "    onXe");
    }

    #[gpui::test]
    async fn tab_indents_the_lines_of_a_selection_that_spans_several(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        retype("one\n\ntwo\nthree", cx);
        cx.simulate_keystrokes(&secondary("home"));
        cx.simulate_keystrokes("shift-down shift-down shift-end tab");
        assert_eq!(text(&editor, cx), "    one\n\n    two\nthree");
        // The lines stay selected, so Tab again indents them again.
        cx.simulate_keystrokes("tab");
        assert_eq!(text(&editor, cx), "        one\n\n        two\nthree");

        // A selection inside one line is typed over.
        cx.simulate_keystrokes("down home shift-right tab");
        assert_eq!(text(&editor, cx), "        one\n\n        two\n    hree");
    }

    #[gpui::test]
    async fn ctrl_slash_comments_the_selected_lines_the_way_the_language_does(
        cx: &mut TestAppContext,
    ) {
        let (editor, _, cx) = editor(cx).await;
        let original = "fn main() {\n    run();\n}";
        retype(original, cx);
        cx.simulate_keystrokes(&secondary("home"));
        cx.simulate_keystrokes("shift-down shift-end");
        cx.simulate_keystrokes(&secondary("/"));
        assert_eq!(text(&editor, cx), "// fn main() {\n//     run();\n}");
        // The lines stay selected, so the same keys take the comments off.
        cx.simulate_keystrokes(&secondary("/"));
        assert_eq!(text(&editor, cx), original);

        editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
        assert_eq!(text(&editor, cx), "// fn main() {\n//     run();\n}");
    }

    fn selected(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Range<usize> {
        editor.read_with(cx, |editor, _| editor.selection.range.clone())
    }

    #[gpui::test]
    async fn ctrl_f_selects_matches_as_the_query_is_typed_and_enter_steps_on(
        cx: &mut TestAppContext,
    ) {
        let (editor, _, cx) = editor(cx).await;
        let original = "one two\nONE\none two";
        retype(original, cx);
        cx.simulate_keystrokes(&secondary("home"));
        cx.simulate_keystrokes(&secondary("f"));
        cx.simulate_input("one");
        assert_eq!(selected(&editor, cx), 0..3);
        cx.simulate_keystrokes("enter");
        assert_eq!(
            selected(&editor, cx),
            8..11,
            "a query in small letters finds ONE"
        );
        cx.simulate_keystrokes("enter enter");
        assert_eq!(
            selected(&editor, cx),
            0..3,
            "the last match steps on to the first"
        );
        cx.simulate_keystrokes("shift-enter");
        assert_eq!(selected(&editor, cx), 12..15);
        // Tab and typing stay in the field.
        cx.simulate_keystrokes("tab");
        assert_eq!(text(&editor, cx), original);

        cx.simulate_keystrokes("escape");
        editor.update_in(cx, |editor, window, _| {
            assert!(editor.find.is_none());
            assert!(editor.focus_handle.is_focused(window));
        });
        // The match is still selected, so typing replaces it.
        cx.simulate_input("1");
        assert_eq!(text(&editor, cx), "one two\nONE\n1 two");
    }

    #[gpui::test]
    async fn ctrl_f_searches_for_the_selected_text_and_follows_edits(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        retype("beta alpha\nbeta", cx);
        cx.simulate_keystrokes(&secondary("home"));
        cx.simulate_keystrokes(&word("shift-right"));
        cx.simulate_keystrokes(&secondary("f"));
        // The selection is the first match, and Enter goes to the second.
        assert_eq!(selected(&editor, cx), 0..4);
        cx.simulate_keystrokes("enter");
        assert_eq!(selected(&editor, cx), 11..15);

        // Text typed into the file adds a match and moves the ones after it.
        editor.update(cx, |editor, cx| editor.insert(Some(0..0), "beta ", cx));
        cx.simulate_keystrokes("enter");
        assert_eq!(selected(&editor, cx), 5..9);
        cx.simulate_keystrokes("enter");
        assert_eq!(selected(&editor, cx), 16..20);
    }

    #[gpui::test]
    async fn find_counts_and_steps_to_the_matches_in_removed_lines_that_show(
        cx: &mut TestAppContext,
    ) {
        let (editor, _, cx) = editor_on(Source::Uncommitted, SYNTAX_SAMPLE, cx).await;
        let sample = text(&editor, cx);
        let replaced = sample.find("    private final").unwrap();
        let cafe = sample.find("final").unwrap();
        let limit = sample.rfind("final").unwrap();
        let count = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, cx| {
                editor
                    .find_count(editor.find.as_ref().unwrap(), cx)
                    .unwrap()
            })
        };
        // The fills behind the match in the removed line.
        let removed_fills = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, cx| {
                let colors = &cx.theme().colors;
                let document = editor.document.as_ref().unwrap().read(cx);
                let line = document.base_line_range(2).unwrap();
                let fills = editor.find_fills(DocumentSide::Base, &line, colors);
                let fill = |color| fills.iter().all(|(_, fill)| *fill == color);
                (fills.len(), fill(colors.selection), fill(colors.find_match))
            })
        };
        cx.simulate_keystrokes(&secondary("f"));
        cx.simulate_input("final");
        // The removed line shows above the line that replaced it, so its match comes first, in
        // the selection's color, with the cursor waiting under it.
        assert_eq!(count(cx), "1 of 3");
        assert_eq!(selected(&editor, cx), replaced..replaced);
        assert_eq!(removed_fills(cx), (1, true, false));
        cx.simulate_keystrokes("enter");
        assert_eq!(count(cx), "2 of 3");
        assert_eq!(selected(&editor, cx), cafe..cafe + "final".len());
        assert_eq!(removed_fills(cx), (1, false, true));
        cx.simulate_keystrokes("enter enter");
        assert_eq!(
            count(cx),
            "1 of 3",
            "the last match steps on to the removed one"
        );
        cx.simulate_keystrokes("shift-enter");
        assert_eq!(selected(&editor, cx), limit..limit + "final".len());

        // Plain shows no removed lines, so there's nothing to find in them.
        editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
        assert_eq!(count(cx), "2 of 2");
        assert_eq!(removed_fills(cx).0, 0);
    }

    #[gpui::test]
    async fn undoing_a_change_leaves_the_cursor_unfolded(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        cx.simulate_keystrokes(&secondary("end"));
        cx.simulate_input("x");
        cx.run_until_parked();
        editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
        cx.run_until_parked();
        editor.read_with(cx, |editor, cx| {
            let line = editor
                .text(cx)
                .unwrap()
                .byte_to_line(editor.selection.cursor());
            assert!(editor.row_of(line).is_some());
        });
    }

    #[gpui::test]
    async fn undo_takes_back_the_typing_since_the_cursor_last_moved(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        let original = text(&editor, cx);
        cx.simulate_input("one");
        cx.simulate_keystrokes("right");
        cx.simulate_input("two");
        editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
        assert!(text(&editor, cx).starts_with("one"));
        editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
        assert_eq!(text(&editor, cx), original);
    }

    fn goal(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<Goal> {
        editor.read_with(cx, |editor, _| editor.goal)
    }

    #[gpui::test]
    async fn left_or_right_on_a_selection_forgets_the_goal(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        for key in ["left", "right"] {
            cx.simulate_keystrokes("shift-down");
            assert!(goal(&editor, cx).is_some());
            cx.simulate_keystrokes(key);
            assert_eq!(goal(&editor, cx), None, "after {key}");
        }
    }

    /// Sets a goal with Down, then checks that `step` forgets it.
    fn forgets_the_goal(
        editor: &Entity<Editor>,
        cx: &mut VisualTestContext,
        name: &str,
        step: impl FnOnce(&mut VisualTestContext),
    ) {
        cx.simulate_keystrokes("down");
        assert!(goal(editor, cx).is_some());
        step(cx);
        assert_eq!(goal(editor, cx), None, "after {name}");
    }

    #[gpui::test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the test clicks at window pixels"
    )]
    async fn clicks_undo_and_select_all_forget_the_goal(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        cx.simulate_input("x");
        let inside = editor.read_with(cx, |editor, _| {
            let layouts = editor.layouts.borrow();
            let row = layouts.first().unwrap();
            point(px(300.), row.bounds.center().y)
        });
        forgets_the_goal(&editor, cx, "click", |cx| {
            crate::test_support::click(cx, inside)
        });
        forgets_the_goal(&editor, cx, "double click", |cx| {
            cx.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position: inside,
                modifiers: Modifiers::none(),
                click_count: 2,
                first_mouse: false,
            });
            cx.simulate_mouse_up(inside, MouseButton::Left, Modifiers::none());
        });
        forgets_the_goal(&editor, cx, "undo", |cx| {
            cx.simulate_keystrokes(&secondary("z"))
        });
        forgets_the_goal(&editor, cx, "select all", |cx| {
            cx.simulate_keystrokes(&secondary("a"))
        });
        forgets_the_goal(&editor, cx, "an input method's selection", |cx| {
            editor.update_in(cx, |editor, window, cx| {
                editor.set_selected_text_range(0..1, window, cx)
            })
        });
    }

    #[gpui::test]
    async fn keys_move_by_row_on_a_wrapped_line(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor(cx).await;
        let long = "word ".repeat(100);
        cx.simulate_input(&format!("{long}\n"));
        cx.simulate_keystrokes(&secondary("home"));
        let at = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| {
                let cursor = editor.selection.cursor();
                let layouts = editor.layouts.borrow();
                let layout = layouts.iter().find(|layout| layout.line == 0).unwrap();
                (cursor, layout.row_of(cursor))
            })
        };
        // Down stays on the line, at the start of its next row.
        cx.simulate_keystrokes("down");
        let (start, row) = at(cx);
        assert_eq!((row, &long[start - 1..start]), (1, " "));
        // End stops on the row's last character, then goes on to the line's end.
        cx.simulate_keystrokes("end");
        let (end, row) = at(cx);
        assert_eq!((row, &long[end..end + 1]), (1, " "));
        cx.simulate_keystrokes("end");
        assert_eq!(at(cx).0, long.len());
        let (_, last) = at(cx);
        assert!(last > 1);
        // Home goes back to the start of the row, then of the line.
        cx.simulate_keystrokes("home");
        let (start, row) = at(cx);
        assert_eq!((row, &long[start - 1..start]), (last, " "));
        cx.simulate_keystrokes("home");
        assert_eq!(at(cx), (0, 0));
        // Up from the next line lands on the last row, not the first.
        cx.simulate_keystrokes("end end down home up");
        assert_eq!(at(cx).1, last);
    }

    #[gpui::test]
    async fn a_commits_file_ignores_typing(cx: &mut TestAppContext) {
        let source = Source::Commit("5e35ea9".into());
        let (editor, _, cx) = editor_on(source, "crates/ui/src/lib.rs", cx).await;
        let original = text(&editor, cx);
        cx.simulate_input("x");
        cx.simulate_keystrokes("enter backspace");
        // Tab on a selection of several lines indents them, in a file that can change.
        cx.simulate_keystrokes(&secondary("a"));
        cx.simulate_keystrokes("tab");
        assert_eq!(text(&editor, cx), original);
    }

    /// An editor on the sample file a merge left two conflicts in, told that it's conflicted as
    /// the project view tells it.
    async fn conflicted_editor(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext) {
        let source = Source::Uncommitted;
        let (editor, _, cx) = editor_in(HARBOR_ROOT, source, CONFLICTED_SAMPLE, cx).await;
        editor.update(cx, |editor, cx| editor.set_conflicted(true, cx));
        (editor, cx)
    }

    /// [`conflicted_editor`] with the file's two sides read, so it shows three panes.
    async fn three_panes_editor(
        cx: &mut TestAppContext,
    ) -> (Entity<Editor>, &mut VisualTestContext) {
        let source = Source::Uncommitted;
        let (editor, git, cx) = editor_in(HARBOR_ROOT, source, CONFLICTED_SAMPLE, cx).await;
        let projects = cx.new(|_| fixtures::trusting(git));
        let (root, path) = (Path::new(HARBOR_ROOT), Path::new(CONFLICTED_SAMPLE));
        let read = projects.update(cx, |projects, cx| {
            projects.open_conflict_sides(root, path, cx)
        });
        let sides = read.await.unwrap();
        editor.update(cx, |editor, cx| {
            editor.set_conflicted(true, cx);
            editor.set_conflict_sides(sides, cx);
        });
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| editor.shows_panes()));
        (editor, cx)
    }

    fn side_labels(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
        editor.read_with(cx, |editor, _| {
            let label = |row: &&Row| matches!(row, Row::SideLabel { .. });
            editor.rows.iter().filter(label).count()
        })
    }

    #[gpui::test]
    async fn only_a_conflicted_file_shows_its_conflicts_as_sides(cx: &mut TestAppContext) {
        let source = Source::Uncommitted;
        let (editor, _, cx) = editor_in(HARBOR_ROOT, source, CONFLICTED_SAMPLE, cx).await;
        assert_eq!(side_labels(&editor, cx), 0);
        editor.update(cx, |editor, cx| editor.set_conflicted(true, cx));
        assert_eq!(side_labels(&editor, cx), 4);
        editor.update(cx, |editor, cx| editor.set_mode(Mode::Plain, cx));
        assert_eq!(side_labels(&editor, cx), 0);
    }

    #[gpui::test]
    async fn answering_both_sides_settles_a_conflict_as_one_undo_step(cx: &mut TestAppContext) {
        let (editor, cx) = conflicted_editor(cx).await;
        let conflicted = text(&editor, cx);
        editor.update(cx, |editor, cx| {
            editor.answer(1, ConflictSide::Theirs, Answer::Accepted, cx);
        });
        assert_eq!(text(&editor, cx), conflicted);
        editor.update(cx, |editor, cx| {
            editor.answer(1, ConflictSide::Ours, Answer::Accepted, cx);
        });
        cx.run_until_parked();
        let settled = text(&editor, cx);
        // Theirs was answered first, so its lines come first.
        assert!(settled.contains(
            "    let size = base * scale;\n    let size = size.max(MIN_FONT);\n    \
             size.round()\n    size.round()\n}"
        ));
        assert_eq!(side_labels(&editor, cx), 2);

        editor.update_in(cx, |editor, window, cx| editor.undo(&Undo, window, cx));
        cx.run_until_parked();
        assert_eq!(text(&editor, cx), conflicted);
        assert_eq!(side_labels(&editor, cx), 4);
    }

    #[gpui::test]
    async fn an_accepted_sides_lines_cross_into_the_result_of_the_three_panes(
        cx: &mut TestAppContext,
    ) {
        use components::PaneRow;
        use pane_view::Landing;

        let (editor, cx) = three_panes_editor(cx).await;
        let sliding =
            |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.panes.sliding());
        assert_eq!(sliding(cx), None);

        // The first answer leaves the file as it is, and its lines land in the band.
        editor.update(cx, |editor, cx| {
            editor.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
        });
        assert_eq!(sliding(cx), Some((ConflictSide::Theirs, Landing::Band(0))));
        cx.executor().advance_clock(PaneRow::SLIDE);
        cx.run_until_parked();
        assert_eq!(sliding(cx), None);

        // The second settles the conflict, and its lines land under the first's.
        editor.update(cx, |editor, cx| {
            editor.answer(0, ConflictSide::Ours, Answer::Accepted, cx);
        });
        assert_eq!(
            sliding(cx),
            Some((ConflictSide::Ours, Landing::Lines(2..3)))
        );
        let settled = text(&editor, cx);
        assert_eq!(
            settled.lines().nth(2),
            Some("    window.scale_factor() * settings.ui_scale")
        );
        // A dismissed side has nothing to cross.
        editor.update(cx, |editor, cx| {
            editor.answer(0, ConflictSide::Ours, Answer::Dismissed, cx);
        });
        assert_eq!(
            sliding(cx),
            Some((ConflictSide::Ours, Landing::Lines(2..3)))
        );
        // An edit drops a slide under way.
        cx.simulate_input("x");
        assert_eq!(sliding(cx), None);
    }

    #[gpui::test]
    async fn find_leaves_out_the_marker_lines_a_conflicts_labels_stand_for(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = conflicted_editor(cx).await;
        let conflicted = text(&editor, cx);
        let selected = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.selection.range.clone())
        };
        let cursor = selected(cx);
        cx.simulate_keystrokes(&secondary("f"));
        // Only the marker lines say HEAD, and they don't show.
        cx.simulate_input("HEAD");
        assert_eq!(selected(cx), cursor);
        // A side's own lines are text to find, both of them.
        cx.simulate_keystrokes(&secondary("a"));
        cx.simulate_input("scale_factor");
        let ours = conflicted.find("scale_factor").unwrap();
        assert_eq!(selected(cx), ours..ours + "scale_factor".len());
        cx.simulate_keystrokes("enter");
        let theirs = conflicted.rfind("scale_factor").unwrap();
        assert_eq!(selected(cx), theirs..theirs + "scale_factor".len());
        // Escape closes the field and leaves the conflict as it was.
        cx.simulate_keystrokes("escape");
        assert_eq!(text(&editor, cx), conflicted);
        assert_eq!(side_labels(&editor, cx), 4);
        editor.update_in(cx, |editor, window, _| {
            assert!(editor.focus_handle.is_focused(window));
        });
    }

    #[gpui::test]
    async fn find_in_the_three_panes_reaches_a_conflict_once_it_settles_into_the_result(
        cx: &mut TestAppContext,
    ) {
        let (editor, cx) = three_panes_editor(cx).await;
        let conflicted = text(&editor, cx);
        let selected = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.selection.range.clone())
        };
        let count = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, cx| {
                let find = editor.find.as_ref().unwrap();
                editor.find_count(find, cx).unwrap()
            })
        };
        cx.simulate_keystrokes(&secondary("f"));
        // Both sides say scale_factor, but only the side panes show them.
        cx.simulate_input("scale_factor");
        assert_eq!(count(cx), "No matches");

        editor.update(cx, |editor, cx| {
            editor.answer(0, ConflictSide::Ours, Answer::Accepted, cx);
            editor.answer(0, ConflictSide::Theirs, Answer::Dismissed, cx);
        });
        cx.run_until_parked();
        assert_eq!(count(cx), "1 match");
        cx.simulate_keystrokes("enter");
        assert_eq!(count(cx), "1 of 1");
        let settled = text(&editor, cx);
        let ours = settled.find("scale_factor").unwrap();
        assert_eq!(selected(cx), ours..ours + "scale_factor".len());

        // Escape closes the field and leaves the other conflict in the panes.
        cx.simulate_keystrokes("escape");
        assert_ne!(settled, conflicted);
        assert!(editor.read_with(cx, |editor, _| editor.shows_panes()));
        editor.update_in(cx, |editor, window, _| {
            assert!(editor.find.is_none());
            assert!(editor.focus_handle.is_focused(window));
        });
    }

    #[gpui::test]
    async fn the_cursor_and_edits_stay_off_marker_lines(cx: &mut TestAppContext) {
        let (editor, cx) = conflicted_editor(cx).await;
        let conflicted = text(&editor, cx);
        let ours = "    window.scale_factor() * settings.ui_scale";
        let ours_end = conflicted.find(ours).unwrap() + ours.len();
        let theirs = conflicted.find("    window.scale_factor().max").unwrap();
        let cursor = |cx: &mut VisualTestContext| {
            editor.read_with(cx, |editor, _| editor.selection.cursor())
        };

        editor.update_in(cx, |editor, window, cx| {
            editor.move_cursor(ours_end, false, window, cx)
        });
        // Past the end of ours is theirs, with the marker line between them stepped over.
        cx.simulate_keystrokes("right");
        assert_eq!(cursor(cx), theirs);
        // Backspace there would join theirs onto the marker.
        cx.simulate_keystrokes("backspace");
        assert_eq!(text(&editor, cx), conflicted);
        cx.simulate_keystrokes("left");
        assert_eq!(cursor(cx), ours_end);
        cx.simulate_keystrokes("delete");
        assert_eq!(text(&editor, cx), conflicted);
        // Typing on a side's own line still edits it.
        cx.simulate_input("x");
        assert!(text(&editor, cx).contains(&format!("{ours}x\n=======")));
    }

    #[gpui::test]
    async fn resting_on_a_symbol_shows_what_the_server_says_until_the_pointer_leaves(
        cx: &mut TestAppContext,
    ) {
        let (editor, _, cx) = editor_on(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
        let (call, line) = editor.read_with(cx, |editor, cx| {
            let text = editor.text(cx).unwrap();
            let call = text.to_string().find("shorten(&greeting)").unwrap();
            (call, text.byte_to_line(call))
        });
        let (over, beside, hinted) = editor.read_with(cx, |editor, _| {
            let layouts = editor.layouts.borrow();
            let layout = layouts.iter().find(|layout| layout.line == line).unwrap();
            let at = layout.position_of(call + 1, editor.scroll_x);
            let (x, y) = (at.x, at.y + layout.line_height() / 2.);
            let end = layout.bounds.right() - layout.bounds.size.width / 10.;
            let hinted = layouts
                .iter()
                .find(|layout| layout.text().contains("let greeting"))
                .map(|layout| layout.text().to_owned());
            (point(x, y), point(end, y), hinted)
        });
        // The fake server's inferred type shows after the binding.
        assert!(
            hinted.is_some_and(|text| text.contains("let greeting: String = ")),
            "no hint"
        );

        cx.simulate_mouse_move(over, None, Modifiers::none());
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| {
            editor.hover.as_ref().is_some_and(|hover| !hover.shown)
        }));
        cx.executor().advance_clock(hover::HOVER_DELAY);
        cx.run_until_parked();
        editor.read_with(cx, |editor, cx| {
            let hover = editor.hover.as_ref().unwrap();
            assert!(hover.shown);
            let info = hover.info.as_ref().unwrap();
            assert!(info.markdown.contains("fn shorten(text: &str) -> String"));
            assert!(editor.hover_card(line, cx).is_some());
        });

        // Past the end of the line is off the text: the card waits briefly, then closes.
        cx.simulate_mouse_move(beside, None, Modifiers::none());
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| editor.hover.is_some()));
        cx.executor().advance_clock(hover::HOVER_DELAY);
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| editor.hover.is_none()));

        // A change to the text, as a reload makes, closes the card. An offset from lines painted
        // before it that's now past the end opens none.
        editor.update(cx, |editor, cx| {
            editor.hover(call + 1, gpui::Pixels::ZERO, cx)
        });
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| editor.hover.is_some()));
        let document = editor.read_with(cx, |editor, _| editor.document.clone().unwrap());
        document.update(cx, |document, cx| document.edit(0..0, "// ", cx));
        cx.run_until_parked();
        assert!(editor.read_with(cx, |editor, _| editor.hover.is_none()));
        editor.update(cx, |editor, cx| {
            let past_the_end = editor.text(cx).unwrap().len_bytes() + 10;
            editor.hover(past_the_end, gpui::Pixels::ZERO, cx);
            assert!(editor.hover.is_none());
        });
    }

    #[gpui::test]
    async fn ctrl_click_on_a_symbol_moves_the_cursor_to_its_definition(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor_on(Source::Uncommitted, LANGUAGE_SAMPLE, cx).await;
        let (call, declared) = editor.read_with(cx, |editor, cx| {
            let text = editor.text(cx).unwrap().to_string();
            let call = text.find("shorten(&greeting)").unwrap();
            (call, text.find("fn shorten").unwrap() + "fn ".len())
        });
        let over = editor.read_with(cx, |editor, cx| {
            let line = editor.text(cx).unwrap().byte_to_line(call);
            let layouts = editor.layouts.borrow();
            let layout = layouts.iter().find(|layout| layout.line == line).unwrap();
            let at = layout.position_of(call + 1, editor.scroll_x);
            point(at.x, at.y + layout.line_height() / 2.)
        });
        let ctrl = cx.update(|_, cx| Modifiers::secondary_key(cx));
        let link =
            |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.link.clone());

        cx.simulate_mouse_move(over, None, Modifiers::none());
        assert_eq!(link(cx), None);
        cx.simulate_mouse_move(over, None, ctrl);
        assert_eq!(link(cx), Some(call..call + "shorten".len()));
        cx.simulate_click(over, ctrl);
        cx.run_until_parked();
        let cursor = editor.read_with(cx, |editor, _| editor.selection.cursor());
        assert_eq!(cursor, declared);
    }

    fn token_at(
        document: &Document,
        viewport: &SyntaxViewport,
        side: DocumentSide,
        byte: usize,
    ) -> Option<TokenRole> {
        document
            .syntax_spans(viewport, side)
            .iter()
            .find(|span| span.bytes().contains(&byte))
            .map(model::TokenSpan::role)
    }

    #[gpui::test]
    async fn syntax_follows_real_viewports_sides_and_edits(cx: &mut TestAppContext) {
        let (editor, _, cx) = editor_on(Source::Uncommitted, SYNTAX_SAMPLE, cx).await;
        let (document, viewport) = editor.read_with(cx, |editor, _| {
            (
                editor.document().unwrap().clone(),
                editor.syntax_viewport.clone(),
            )
        });
        let visible_token_at =
            |document: &Document, side, byte| token_at(document, &viewport, side, byte);
        document.read_with(cx, |document, _| {
            let base = document.base_snapshot().rope().to_string();
            let new = document.text().to_string();
            assert_eq!(
                visible_token_at(document, DocumentSide::Base, base.find("404").unwrap()),
                Some(TokenRole::Number)
            );
            assert_eq!(
                visible_token_at(document, DocumentSide::New, new.find("café").unwrap()),
                Some(TokenRole::String)
            );
            assert_eq!(
                visible_token_at(document, DocumentSide::Base, base.find("old").unwrap()),
                Some(TokenRole::String)
            );
            assert_eq!(
                visible_token_at(document, DocumentSide::New, new.find("24").unwrap()),
                Some(TokenRole::Number)
            );
            assert_eq!(
                visible_token_at(
                    document,
                    DocumentSide::New,
                    document.text().line_to_byte(55) + 7
                ),
                None
            );
        });

        editor.update_in(cx, |editor, _, cx| editor.reveal(54..58, cx));
        cx.run_until_parked();
        document.read_with(cx, |document, _| {
            assert_eq!(
                visible_token_at(
                    document,
                    DocumentSide::New,
                    document.text().line_to_byte(55) + 7
                ),
                Some(TokenRole::Comment)
            );
        });

        editor.update_in(cx, |editor, _, cx| editor.set_mode(Mode::Plain, cx));
        let scroll_to = |cx: &mut VisualTestContext, line| {
            editor.update_in(cx, |editor, _, cx| {
                editor.list.scroll_to(gpui::ListOffset {
                    item_ix: line,
                    offset_in_item: Pixels::ZERO,
                });
                cx.notify();
            });
        };
        scroll_to(cx, 55);
        let edit = document.read_with(cx, |document, _| document.text().line_to_byte(66));
        document.update(cx, |document, cx| {
            document.edit(
                edit..edit,
                "     */\r\n    private static int live = 7;\r\n    /*\r\n",
                cx,
            );
            // The colors stay while the edited text is parsed again.
            assert!(
                !document
                    .syntax_spans(&viewport, DocumentSide::New)
                    .is_empty()
            );
        });
        scroll_to(cx, 66);
        cx.run_until_parked();
        document.read_with(cx, |document, _| {
            let text = document.text().to_string();
            assert!(
                document
                    .syntax_spans(&viewport, DocumentSide::Base)
                    .is_empty()
            );
            assert_eq!(
                visible_token_at(document, DocumentSide::New, text.find("static").unwrap()),
                Some(TokenRole::Keyword)
            );
            assert_eq!(
                visible_token_at(document, DocumentSide::New, text.find("café").unwrap()),
                None
            );
        });

        let git = Arc::new(FakeGit::default());
        let projects = cx.new(|_| Projects::new(git));
        let key = FileKey {
            source: Source::Commit("5e35ea9".into()),
            path: SYNTAX_SAMPLE.into(),
        };
        let commit = projects
            .update(cx, |projects, cx| {
                projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
            })
            .await
            .document()
            .unwrap()
            .clone();
        scroll_to(cx, 110);
        editor.update_in(cx, |editor, _, cx| {
            editor.set_mode(Mode::Changes, cx);
            editor.set_document(Some(commit.clone()), cx);
        });
        cx.run_until_parked();
        let commit_viewport = editor.read_with(cx, |editor, _| editor.syntax_viewport.clone());
        document.read_with(cx, |document, _| {
            assert!(
                document
                    .syntax_spans(&viewport, DocumentSide::New)
                    .is_empty()
            );
        });
        commit.read_with(cx, |document, _| {
            let base = document.base_snapshot().rope().to_string();
            assert!(!document.is_editable());
            assert_eq!(
                token_at(
                    document,
                    &commit_viewport,
                    DocumentSide::Base,
                    base.find("404").unwrap()
                ),
                Some(TokenRole::Number)
            );
            assert!(!document.text().to_string().contains("static int live"));
        });
    }
}
