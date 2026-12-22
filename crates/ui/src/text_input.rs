//! A text field, one line tall or an area that wraps over several. Adapted from GPUI's
//! `examples/input.rs` (Apache-2.0, in this crate's `LICENSE-APACHE`) at the Zed tag pinned in the
//! root `Cargo.toml`: it handles IME composition and the mouse, edits with the actions in
//! `text_editing`, and is styled from the theme.

mod laid;

use std::ops::Range;

use components::draw_again;
use gpui::{
    App, AvailableSpace, Bounds, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill,
    point, prelude::*, relative, size,
};
use model::Rope;
use theme::{ActiveTheme, CARET, HAIRLINE};

use self::laid::Laid;
use crate::{
    key_binding,
    smooth_scroll::SmoothScroll,
    text_editing::{self, Selection, TextEditing, utf16},
};

actions!(text_area, [Up, Down, SelectUp, SelectDown, Newline]);

const CONTEXT: &str = "TextInput";
/// An area's, whose keys also move between rows and break lines.
const AREA: &str = "TextArea";

pub(crate) fn bind_keys(cx: &mut App) {
    let area = Some(AREA);
    cx.bind_keys([
        key_binding("up", Up, area, cx),
        key_binding("down", Down, area, cx),
        key_binding("shift-up", SelectUp, area, cx),
        key_binding("shift-down", SelectDown, area, cx),
        key_binding("enter", Newline, area, cx),
    ]);
}

/// What makes a field an area.
struct Area {
    /// How many rows it's tall. It scrolls past them.
    rows: usize,
    scroll: SmoothScroll,
    /// How far across Up and Down aim for, kept over shorter rows.
    goal: Option<Pixels>,
    /// Whether the next frame scrolls to show the cursor.
    follow: bool,
}

/// Sent whenever the text changes.
pub(crate) struct Changed;

pub(crate) struct TextInput {
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selection: Selection,
    last_layout: Option<Laid>,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
    area: Option<Area>,
}

impl EventEmitter<Changed> for TextInput {}

impl TextInput {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            content: SharedString::default(),
            placeholder: SharedString::default(),
            selection: Selection::default(),
            last_layout: None,
            last_bounds: None,
            is_selecting: false,
            area: None,
        }
    }

    /// A field `rows` rows tall that wraps and takes line breaks.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "comments are written in one, later in the stack")
    )]
    pub fn area(rows: usize, cx: &mut Context<Self>) -> Self {
        Self {
            area: Some(Area {
                rows,
                scroll: SmoothScroll::new(),
                goal: None,
                follow: false,
            }),
            ..Self::new(cx)
        }
    }

    pub fn text(&self) -> &SharedString {
        &self.content
    }

    pub fn cursor_at_end(&self) -> bool {
        self.selection.range == (self.content.len()..self.content.len())
    }

    /// Replaces the text and puts the cursor at its end.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = self.with_line_breaks(&text.into()).into();
        self.selection = Selection::at(self.content.len());
        self.follow_cursor();
        cx.emit(Changed);
        cx.notify();
    }

    pub fn set_placeholder(
        &mut self,
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.is_selecting = true;
        let offset = self.index_for_mouse_position(event.position);
        self.move_cursor(offset, event.modifiers.shift, window, cx);
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            let offset = self.index_for_mouse_position(event.position);
            self.move_cursor(offset, true, window, cx);
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        match (&self.last_bounds, &self.last_layout) {
            (Some(bounds), Some(layout)) => layout.offset_at(position - bounds.origin),
            _ => 0,
        }
    }

    /// `text` with its line breaks as an area keeps them, or as spaces so the field stays one
    /// line.
    fn with_line_breaks(&self, text: &str) -> String {
        let line_break = if self.area.is_some() { "\n" } else { " " };
        text.replace("\r\n", "\n").replace(['\r', '\n'], line_break)
    }

    fn follow_cursor(&mut self) {
        if let Some(area) = &mut self.area {
            area.follow = true;
            area.goal = None;
        }
    }

    /// Scrolls an area so its cursor's row, `top` down the text, is in view, from the next frame.
    fn show_cursor(&mut self, top: Pixels, window: &mut Window) {
        let Some(area) = &mut self.area else {
            return;
        };
        if !std::mem::take(&mut area.follow) {
            return;
        }
        let row = window.line_height();
        let page = row * area.rows as f32;
        let scrolled = -area.scroll.handle().offset().y;
        let scroll = scrolled.min(top).max(top + row - page);
        if scroll != scrolled {
            area.scroll.stop();
            let handle = area.scroll.handle();
            handle.set_offset(point(Pixels::ZERO, -scroll));
            draw_again(window);
        }
    }

    fn move_rows(&mut self, rows: isize, select: bool, window: &Window, cx: &mut Context<Self>) {
        let (Some(area), Some(layout)) = (&self.area, &self.last_layout) else {
            return;
        };
        let cursor = self.selection.cursor();
        let x = area.goal.unwrap_or_else(|| layout.position(cursor).x);
        let offset = match self.content.is_empty() {
            true => 0,
            false => layout.vertical(cursor, rows, x),
        };
        self.selection.move_cursor(offset, select);
        self.follow_cursor();
        if let Some(area) = &mut self.area {
            area.goal = Some(x);
        }
        self.selection_changed(window, cx);
    }

    /// The text as a rope, which the shared movement and UTF-16 functions take.
    fn text_rope(&self) -> Rope {
        Rope::from_str(&self.content)
    }

    /// Replaces `range` with `new_text`, its line breaks as the field takes them, and returns
    /// what it inserted.
    fn splice(&mut self, range: Range<usize>, new_text: &str) -> String {
        let inserted = self.with_line_breaks(new_text);
        self.content =
            (self.content[0..range.start].to_owned() + &inserted + &self.content[range.end..])
                .into();
        inserted
    }

    /// `range`, counted in UTF-16, as bytes.
    fn bytes(&self, range: &Range<usize>) -> Range<usize> {
        utf16::range_from_utf16(&self.text_rope(), range)
    }

    fn selection_changed(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    /// Tells the platform's input method and the view's listeners that the text changed.
    fn text_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.follow_cursor();
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(Changed);
        cx.notify();
    }
}

impl TextEditing for TextInput {
    fn rope(&self, _: &App) -> Option<Rope> {
        Some(self.text_rope())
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
        self.follow_cursor();
        self.selection_changed(window, cx);
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selection.select(0..self.content.len());
        self.selection_changed(window, cx);
    }

    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.selection.replaced(range);
        let inserted = self.splice(range.clone(), text);
        self.selection = Selection::at(range.start + inserted.len());
        self.text_changed(window, cx);
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.text_rope();
        let range = utf16::range_from_utf16(&text, &range_utf16);
        actual_range.replace(utf16::range_to_utf16(&text, &range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(self.selection.to_utf16(&self.text_rope()))
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.bytes(&range_utf16);
        self.selection.select(range);
        self.selection_changed(window, cx);
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let marked = self.selection.marked.as_ref()?;
        Some(utf16::range_to_utf16(&self.text_rope(), marked))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selection.marked = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16.map(|range| self.bytes(&range));
        self.replace(range, new_text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16.map(|range| self.bytes(&range));
        let range = self.selection.replaced(range);
        let inserted = self.splice(range.clone(), new_text);
        let text = self.text_rope();
        self.selection
            .mark(&text, range.start, &inserted, new_selected_range_utf16);
        self.text_changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.selection_bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .next()
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let layout = self.last_layout.as_ref();
        let Some(layout) = layout.filter(|layout| layout.text == self.content) else {
            return Vec::new();
        };
        let range = self.bytes(&range_utf16);
        let rows = layout.rows(&range, bounds.size.width).into_iter();
        rows.map(|row| row + bounds.origin).collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        let offset = last_layout.offset_at(line_point);
        Some(utf16::to_utf16(&self.text_rope(), offset))
    }
}

/// Lays out and paints the text, the selection and the cursor.
struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    laid: Option<Laid>,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
}

impl TextElement {
    /// What the field shows and how: its text, or its placeholder when it's empty.
    fn shown(&self, window: &Window, cx: &App) -> (SharedString, Vec<TextRun>) {
        let input = self.input.read(cx);
        let style = window.text_style();
        let (text, color) = if input.content.is_empty() {
            (input.placeholder.clone(), cx.theme().colors.text_faint)
        } else {
            (input.content.clone(), style.color)
        };
        let run = |len, color: Hsla, underline| TextRun {
            len,
            font: style.font(),
            color,
            background_color: None,
            underline,
            strikethrough: None,
        };
        let runs = match input.selection.marked.as_ref() {
            Some(marked) => {
                let underline = UnderlineStyle {
                    color: Some(color),
                    thickness: HAIRLINE,
                    wavy: false,
                };
                [
                    run(marked.start, color, None),
                    run(marked.len(), color, Some(underline)),
                    run(text.len() - marked.end, color, None),
                ]
                .into_iter()
                .filter(|run| run.len > 0)
                .collect()
            }
            None => vec![run(text.len(), color, None)],
        };
        (text, runs)
    }
}

impl IntoElement for TextElement {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let line_height = window.line_height();
        let Some(area) = &self.input.read(cx).area else {
            style.size.height = line_height.into();
            return (window.request_layout(style, [], cx), ());
        };
        // An empty area takes the pointer over all of it.
        style.min_size.height = (line_height * area.rows as f32).into();
        let (text, runs) = self.shown(window, cx);
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            });
            let laid = Laid::new(text.clone(), &runs, width, window).size();
            size(width.unwrap_or(laid.width), laid.height)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let (text, runs) = self.shown(window, cx);
        let input = self.input.read(cx);
        let width = input.area.as_ref().map(|_| bounds.size.width);
        let laid = Laid::new(text, &runs, width, window);
        let colors = &cx.theme().colors;
        let line_height = window.line_height();
        let selected = input.selection.range.clone();
        let cursor = laid.position(input.selection.cursor());
        let (selection, caret) = if selected.is_empty() {
            let caret = Bounds::new(bounds.origin + cursor, size(CARET, line_height));
            (Vec::new(), Some(fill(caret, colors.text_strong)))
        } else {
            let rows = laid.rows(&selected, bounds.size.width).into_iter();
            let rows = rows.map(|row| fill(row + bounds.origin, colors.selection));
            (rows.collect(), None)
        };
        self.input
            .update(cx, |input, _| input.show_cursor(cursor.y, window));
        PrepaintState {
            laid: Some(laid),
            cursor: caret,
            selection,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        for selected in prepaint.selection.drain(..) {
            window.paint_quad(selected)
        }
        let laid = prepaint.laid.take();
        if let Some(laid) = &laid {
            laid.paint(bounds.origin, window, cx);
        }

        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }

        self.input.update(cx, |input, _cx| {
            input.last_layout = laid;
            input.last_bounds = Some(bounds);
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = div()
            .debug_selector(|| format!("input:{}", self.placeholder))
            .flex()
            .w_full()
            .track_focus(&self.focus_handle(cx))
            .cursor(CursorStyle::IBeam);
        let input = text_editing::attach(input, CONTEXT, cx)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { input: cx.entity() });
        let Some(area) = &self.area else {
            return input.into_any_element();
        };
        div()
            .key_context(AREA)
            .on_action(
                cx.listener(|this, _: &Up, window, cx| this.move_rows(-1, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Down, window, cx| this.move_rows(1, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectUp, window, cx| this.move_rows(-1, true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectDown, window, cx| this.move_rows(1, true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Newline, window, cx| this.replace(None, "\n", window, cx)),
            )
            .w_full()
            .child(
                area.scroll
                    .scrolls(div().id("text-area"), cx)
                    .w_full()
                    .h(window.line_height() * area.rows as f32)
                    .child(input),
            )
            .into_any_element()
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests;
