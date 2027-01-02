//! Draws the editor's rows and the text it scrolls.

use std::ops::Range;

use components::{
    ClosedPanes, ConflictEdge, ConflictEnd, CurrentRow, DiffRow, FoldRow, LineKind, PaneGap,
    Picked, SideLabel,
};
use gpui::{
    AnchoredPositionMode, AnyElement, App, Bounds, ContentMask, Context, CursorStyle, ElementId,
    ElementInputHandler, Hsla, Length, MouseButton, Pixels, TextRun, UnderlineStyle, WeakEntity,
    Window, anchored, canvas, deferred, div, fill, list, point, prelude::*, size,
};
use model::{ConflictSide, Diagnostic, DiagnosticSeverity, Document, DocumentSide, SyntaxViewport};
use theme::{ActiveTheme, CARET, ThemeColors, Typeset, dp};

use super::{
    Editor,
    diff_line::{added_words, removed_words},
    display_line::{DisplayLine, InlineText, Underlines, local_range, runs},
    keys::CONTEXT,
    line::{LineElement, LineInteraction, LineSelection},
    read_only::Look,
    rows::{Mode, Row, STEP},
    side_lines::{SideLine, nth_side},
    syntax::foregrounds,
};
use crate::{
    blame::hang_card,
    text_editing::{self, GoesOn, movement},
};

/// `row` with `card` over what's around it, inside the window. `left` and `top` are from the row's
/// corner.
pub(crate) fn hang(
    row: impl IntoElement,
    card: impl IntoElement,
    (left, top): (Pixels, Length),
    on_hover: impl Fn(bool, &mut App) + 'static,
    window: &Window,
) -> AnyElement {
    let card = div()
        .id("hover-card")
        .debug_selector(|| "hover-card".into())
        // What's under it doesn't take the pointer's clicks or scrolling. The card itself
        // can't do this, or this wouldn't hear that the pointer is on it.
        .occlude()
        .child(card)
        .on_hover(move |hovered, _, cx| on_hover(*hovered, cx));
    let card = anchored()
        .position_mode(AnchoredPositionMode::Local)
        .position(point(left, Pixels::ZERO))
        .snap_to_window_with_margin(dp(8.).to_pixels(window.rem_size()))
        .child(card);
    let card = deferred(card).with_priority(1);
    div()
        .relative()
        .child(row)
        .child(div().absolute().top(top).left_0().child(card))
        .into_any_element()
}

#[derive(Default)]
struct TextStyle {
    /// Faint, without colors.
    dimmed: bool,
    /// The words with a fill behind them.
    words: Vec<(Range<usize>, Hsla)>,
    /// Its syntax colors, when they aren't the document's.
    foregrounds: Option<Vec<(Range<usize>, Hsla)>>,
}

impl Editor {
    fn render_row(
        &self,
        index: usize,
        this: &WeakEntity<Self>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        if self.panes.closes {
            let cells = [0, 1, 2].map(|pane| self.closed_cell(index, pane, this, window, cx));
            return ClosedPanes::measured_row(cells).into_any_element();
        }
        let center = self.render_center(index, this, window, cx);
        if self.shows_panes() {
            return self.beside_sides(index, center, this, window, cx);
        }
        let conflict = self.rows.get(index).and_then(|row| match row {
            Row::Sided { conflict, .. }
            | Row::SideLabel { conflict, .. }
            | Row::ConflictEnd { conflict, .. } => Some(*conflict),
            Row::Line { line, .. } => self.conflicts.result_with(*line),
            _ => None,
        });
        let center = match conflict.is_some() && conflict == self.conflicts.current() {
            true => CurrentRow::new(center).into_any_element(),
            false => center,
        };
        match &self.blame.source {
            Some(source) => hang_card(center, &source.card, index, window, cx),
            None => center,
        }
    }

    /// The three panes put the sides beside this.
    pub(super) fn render_center(
        &self,
        index: usize,
        this: &WeakEntity<Self>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let (Some(row), Some(document)) = (self.rows.get(index), &self.document) else {
            return div().into_any_element();
        };
        let document = document.read(cx);
        let blame = self.blame_mark(index, this, cx);
        let colors = &cx.theme().colors;
        let panes = self.shows_panes();
        // The three panes mark the result whatever the mode, since the sides say what changed.
        let marks = panes || self.shown_mode(cx) != Mode::Plain;
        let word = |kind: LineKind| kind.word_fill(colors);
        let display_line =
            |side, start, text: String, style: &TextStyle, marked: Option<&Range<usize>>| {
                let mut base = window.text_style().to_run(text.len());
                let foregrounds = if style.dimmed {
                    base.color = colors.text_disabled;
                    Vec::new()
                } else {
                    style.foregrounds.clone().unwrap_or_else(|| {
                        foregrounds(
                            document.syntax_spans(&self.syntax_viewport, side),
                            start,
                            &text,
                            &colors.syntax,
                        )
                    })
                };
                // Only the file in the worktree is analyzed.
                let (problems, hints, link) = match side {
                    DocumentSide::New => (
                        problems(document.diagnostics(), start, &text, colors, window),
                        hints(document, &self.syntax_viewport, start, &text, &base, colors),
                        self.link
                            .as_ref()
                            .and_then(|link| local_range(&text, start, link)),
                    ),
                    DocumentSide::Base => (Vec::new(), Vec::new(), None),
                };
                let underlines = Underlines {
                    problems: &problems,
                    marked,
                    link: link.as_ref(),
                };
                let styles = runs(&text, base, &foregrounds, &style.words, underlines);
                DisplayLine::compose(start, text, styles, &hints).into()
            };
        // A line of the text, which the cursor can sit on.
        let text_line = |line: usize, kind, style: TextStyle| {
            let (start, text) = self.shown_line(document.text(), line);
            let number = self.conflicts.blank_on(line).is_none().then_some(line + 1);
            let end = start + text.len();
            let selected = &self.selection.range;
            let selection = (selected.start <= end
                && selected.end >= start
                && !selected.is_empty())
            .then(|| {
                let from = selected.start.max(start);
                let to = selected.end.min(end);
                let past_end = selected.end > end;
                // A fold or a removed line between two lines sets their parts apart.
                let beside = |row: Option<usize>| self.rows.get(row?)?.text_line();
                LineSelection {
                    bytes: from..to,
                    past_end,
                    goes_on: GoesOn {
                        above: selected.start < start
                            && beside(index.checked_sub(1)).is_some_and(|above| above + 1 == line),
                        below: past_end && beside(Some(index + 1)) == Some(line + 1),
                    },
                }
            });
            let cursor = self.selection.cursor();
            let focused = self.focus_handle.is_focused(window);
            let marked = self
                .selection
                .marked
                .as_ref()
                .and_then(|range| local_range(&text, start, range));
            let cursor = (focused && (start..=end).contains(&cursor)).then_some(cursor);
            let element = LineElement {
                display: display_line(DocumentSide::New, start, text, &style, marked.as_ref()),
                fills: self.find_fills(DocumentSide::New, &(start..end), colors),
                interaction: Some(LineInteraction {
                    line,
                    selection,
                    cursor,
                    autoscroll: self.autoscroll.then(|| this.clone()),
                    layouts: self.layouts.clone(),
                    selected_rows: self.selected_rows.clone(),
                }),
                scroll_x: self.scroll_x,
                wrap: self.wrap_indent(),
            };
            let stepped_to = self.conflicts.current_stray() == Some(line);
            let row = DiffRow::new(kind, number, element)
                .caret(cursor.is_some())
                .picked(stepped_to.then_some(Picked::Next))
                .narrow(panes)
                .blame(blame.clone())
                .marks(self.marks_rows());
            let Some((x, row_below, card)) = self.hover_card(line, cx) else {
                return row.into_any_element();
            };
            // The card hangs from this row, which in the three panes starts a pane in.
            let x = if panes {
                x - self.list.viewport_bounds().size.width / 3.
            } else {
                x
            };
            // Right below the row it's on, so the pointer reaches it without crossing other text,
            // from where it rests.
            let top = window.line_height() * (row_below + 1) as f32;
            let this = this.clone();
            let on_hover = move |hovered, cx: &mut App| {
                this.update(cx, |this, cx| this.hover_card_hovered(hovered, cx))
                    .ok();
            };
            hang(row, card, (x, top.into()), on_hover, window)
        };
        match row.clone() {
            Row::Line { line, .. } if self.conflicts.is_stray(line) => {
                let len = movement::line(document.text(), line).1.len();
                let style = TextStyle {
                    foregrounds: Some(vec![(0..len, colors.diff_modified)]),
                    ..TextStyle::default()
                };
                text_line(line, LineKind::Marker, style)
            }
            Row::Line { line, added, pair } => {
                let kind = if added && marks {
                    LineKind::Added
                } else {
                    LineKind::Context
                };
                let words = pair.zip(word(kind)).filter(|_| marks).map(|(pair, fill)| {
                    let (_, text) = movement::line(document.text(), line);
                    added_words(document, &text, pair, fill)
                });
                let style = TextStyle {
                    words: words.unwrap_or_default(),
                    ..TextStyle::default()
                };
                text_line(line, kind, style)
            }
            Row::Sided {
                line: shown,
                live,
                conflict,
                side,
            } => {
                // What won't go into the result reads as set aside.
                let dimmed = side == ConflictSide::Base || self.conflicts.dismissed(conflict, side);
                let kind = shown.kind(dimmed);
                let held = if live {
                    document.text()
                } else {
                    self.conflicts.unsettled()
                };
                match shown {
                    SideLine::Own { line, in_file, .. } if live => {
                        let words = self.changed_in(held, shown, cx).filter(|_| !dimmed);
                        let (_, text) = movement::line(held, line);
                        let style = TextStyle {
                            dimmed,
                            words: words.unwrap_or_default(),
                            foregrounds: self.side_foregrounds(side, in_file, &text, cx),
                        };
                        text_line(line, kind, style)
                    }
                    _ => {
                        let look = Look::of(dimmed);
                        let content = self.conflict_line(held, shown, side, look, window, cx);
                        // A file one side deleted has only its own lines to number.
                        let number = self.conflicts.whole().and(shown.of(side, side));
                        let number = number.map(|line| line + 1);
                        let row = DiffRow::new(kind, number, div().children(content));
                        read_only(row.blame(blame).marks(self.marks_rows()))
                    }
                }
            }
            Row::SideLabel { conflict, side } => self.render_side_label(conflict, side, this, cx),
            Row::ConflictEnd { conflict, side } => {
                let id = ElementId::Name(format!("edge-{conflict}-end").into());
                let answer = self.conflicts.answer(conflict, side);
                read_only(ConflictEnd::new(ConflictEdge::new(id, answer)))
            }
            Row::Bar { conflict } => self.render_result_bar(conflict),
            Row::Gap => PaneGap.into_any_element(),
            Row::Band { conflict, nth } => self.render_band(conflict, nth, window, cx),
            Row::Removed { line, pair } => {
                let text = document.base_line(line);
                let bytes = document.base_line_range(line).unwrap_or_default();
                let words = pair
                    .zip(word(LineKind::Removed))
                    .filter(|_| marks)
                    .map(|(pair, fill)| removed_words(document, line, pair, fill))
                    .unwrap_or_default();
                let element = LineElement {
                    display: display_line(
                        DocumentSide::Base,
                        bytes.start,
                        text.to_owned(),
                        &TextStyle {
                            words,
                            ..TextStyle::default()
                        },
                        None,
                    ),
                    fills: self.find_fills(DocumentSide::Base, &bytes, colors),
                    scroll_x: self.scroll_x,
                    wrap: self.wrap_indent(),
                    interaction: None,
                };
                let row = DiffRow::new(LineKind::Removed, None, element).blame(blame);
                read_only(row.marks(self.marks_rows()))
            }
            Row::Fold { lines, down, up } => self.render_fold(lines, down, up, this),
        }
    }

    /// The base both sides started from has no buttons and no answer. Neither has any side outside
    /// the conflict screen.
    fn render_side_label(
        &self,
        index: usize,
        side: ConflictSide,
        this: &WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let Some(framed) = self.conflicts.framed().get(index) else {
            return div().into_any_element();
        };
        let name = match side {
            ConflictSide::Ours => "Ours",
            ConflictSide::Base => "Base",
            ConflictSide::Theirs => "Theirs",
        };
        let id = ElementId::Name(format!("edge-{index}-{name}").into());
        let edge = ConflictEdge::new(id, self.conflicts.answer(index, side));
        let called = match side {
            ConflictSide::Ours | ConflictSide::Theirs => self.panes.names()[nth_side(side)].clone(),
            ConflictSide::Base => framed.conflict.label(side).to_owned(),
        };
        let label = SideLabel::new(name, called, edge);
        let label = match side {
            ConflictSide::Base => label.muted(true),
            _ if self.on_conflict_screen => {
                label.trailing(self.answer_buttons(index, side, this, cx))
            }
            _ => label,
        };
        let whole = self.conflicts.whole();
        let deleted = whole.is_some_and(|whole| whole.deleted() == side);
        read_only(
            div()
                .child(label)
                .children(deleted.then(|| self.render_deleting(cx))),
        )
    }

    fn render_fold(
        &self,
        lines: Range<usize>,
        down: bool,
        up: bool,
        this: &WeakEntity<Self>,
    ) -> AnyElement {
        let reveal = |range: Range<usize>| {
            let this = this.clone();
            move |_: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| this.reveal(range.clone(), cx))
                    .ok();
            }
        };
        FoldRow::new(("fold", lines.start), lines.len(), STEP)
            .when(down, |fold| {
                fold.on_down(reveal(lines.start..lines.start + STEP))
            })
            .when(up, |fold| fold.on_up(reveal(lines.end - STEP..lines.end)))
            .on_all(reveal(lines))
            .into_any_element()
    }

    /// Paints over the rows once they're all painted, since a glide crosses them.
    fn paint_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layouts = self.layouts.borrow();
        let cursor = layouts.iter().find_map(|line| Some((line, line.cursor?)));
        let Some((line, (offset, to))) = cursor else {
            self.caret.hide();
            return;
        };
        let at = self.caret.paint_at(offset, to, window, cx);
        let caret = Bounds::new(at, size(CARET, line.line_height()));
        // Only the text's column, which the line numbers are beside, over the height of the list.
        let (column, page) = (line.visible, self.list.viewport_bounds());
        let bounds = Bounds::from_corners(
            point(column.left(), page.top()),
            point(column.right(), page.bottom()),
        );
        let color = cx.theme().colors.text_strong;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(caret, color));
        });
    }
}

/// A click on the row doesn't place the cursor there.
pub(super) fn read_only(row: impl IntoElement) -> AnyElement {
    div()
        .cursor(CursorStyle::Arrow)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(row)
        .into_any_element()
}

/// Gives disjoint ranges of the line's text. Where problems overlap, the most severe shows. A
/// hint's isn't drawn, since it's in the hover card.
fn problems(
    diagnostics: &[Diagnostic],
    start: usize,
    text: &str,
    colors: &ThemeColors,
    window: &Window,
) -> Vec<(Range<usize>, UnderlineStyle)> {
    let end = start + text.len();
    let spans: Vec<(Range<usize>, DiagnosticSeverity)> = diagnostics
        .iter()
        .take_while(|diagnostic| diagnostic.range.start <= end)
        .filter(|diagnostic| diagnostic.severity != DiagnosticSeverity::Hint)
        .filter_map(|diagnostic| {
            let range = &diagnostic.range;
            let local = if range.is_empty() {
                // One with no width marks the character after it, or before it at a line's end.
                let at = range
                    .start
                    .checked_sub(start)
                    .filter(|&at| at <= text.len())?;
                match text[at..].chars().next() {
                    Some(c) => at..at + c.len_utf8(),
                    None => {
                        let c = text.chars().next_back()?;
                        at - c.len_utf8()..at
                    }
                }
            } else {
                local_range(text, start, range)?
            };
            Some((local, diagnostic.severity))
        })
        .collect();
    let mut edges: Vec<usize> = spans
        .iter()
        .flat_map(|(range, _)| [range.start, range.end])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let thickness = dp(1.5).to_pixels(window.rem_size());
    let mut merged: Vec<(Range<usize>, DiagnosticSeverity)> = Vec::new();
    for pair in edges.windows(2) {
        let piece = pair[0]..pair[1];
        let Some(severity) = spans
            .iter()
            .filter(|(range, _)| range.start <= piece.start && piece.end <= range.end)
            .map(|(_, severity)| *severity)
            .min()
        else {
            continue;
        };
        match merged.last_mut() {
            Some((last, previous)) if last.end == piece.start && *previous == severity => {
                last.end = piece.end
            }
            _ => merged.push((piece, severity)),
        }
    }
    merged
        .into_iter()
        .map(|(range, severity)| {
            let color = match severity {
                DiagnosticSeverity::Error => colors.diff_removed,
                DiagnosticSeverity::Warning => colors.diff_modified,
                DiagnosticSeverity::Information | DiagnosticSeverity::Hint => colors.accent_fg,
            };
            let underline = UnderlineStyle {
                color: Some(color),
                thickness,
                wavy: true,
            };
            (range, underline)
        })
        .collect()
}

pub(super) fn hints(
    document: &Document,
    viewport: &SyntaxViewport,
    start: usize,
    text: &str,
    base: &TextRun,
    colors: &ThemeColors,
) -> Vec<InlineText> {
    let hints = document.inlay_hints(viewport);
    let first = hints.partition_point(|hint| hint.offset < start);
    hints[first..]
        .iter()
        .take_while(|hint| hint.offset <= start + text.len())
        .filter(|hint| text.is_char_boundary(hint.offset - start))
        .map(|hint| {
            let label = hint.label.replace(['\n', '\r'], " ");
            InlineText {
                anchor: hint.offset,
                style: TextRun {
                    len: label.len(),
                    color: colors.text_faint,
                    background_color: Some(colors.surface_panel),
                    underline: None,
                    strikethrough: None,
                    ..base.clone()
                },
                text: label.into(),
            }
        })
        .collect()
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_wrap(cx);
        self.follow_blame(cx);
        self.follow_empty_result(cx);
        let heads = self.render_pane_heads(window, cx);
        // Lines record where they're painted this frame.
        self.layouts.borrow_mut().clear();
        self.selected_rows.borrow_mut().clear();
        let theme = cx.theme();
        let code = cx.density().code;
        let rows = cx.entity().downgrade();
        let laid_out = rows.clone();
        let closed_panes = self.render_closed_panes(&rows);
        let entity = cx.entity();
        let focus_handle = self.focus_handle.clone();
        let editor = div()
            .id("editor")
            .track_focus(&self.focus_handle)
            .debug_selector(|| {
                let file = (self.document.as_ref())
                    .and_then(|document| document.read(cx).key().path.file_name());
                format!("editor:{}", file.unwrap_or_default().to_string_lossy())
            });
        let editor = text_editing::attach(editor, CONTEXT, cx)
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::top))
            .on_action(cx.listener(Self::bottom))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::indent))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::toggle_comment))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::next_conflict))
            .on_action(cx.listener(Self::previous_conflict))
            .on_action(cx.listener(Self::open_find))
            .on_action(cx.listener(Self::close_find))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_modifiers_changed(cx.listener(Self::on_modifiers_changed))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered {
                    this.link = None;
                    this.leave_text(cx);
                }
            }))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .pb_1()
            // The panes' names sit right under the header.
            .when(heads.is_none(), |editor| editor.pt_1())
            .cursor(if self.link.is_some() {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            })
            .font_family(theme.fonts.code.clone())
            .typeset(code)
            .text_color(theme.colors.text)
            .whitespace_nowrap()
            .children(heads)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        list(self.list.clone(), move |index, window, cx| {
                            let Some(editor) = rows.upgrade() else {
                                return div().into_any_element();
                            };
                            editor.read(cx).render_row(index, &rows, window, cx)
                        })
                        .size_full()
                        .pb(self.room_below),
                    )
                    .children(closed_panes),
            )
            .child(
                self.scroll
                    .wheel_layer_then(cx, cx.listener(Self::on_scroll)),
            )
            .child(
                canvas(
                    move |_, window, cx| {
                        Self::follow_width(&laid_out, window, cx);
                        Self::show_unshown(&laid_out, window, cx);
                        Self::schedule_syntax(&laid_out, cx);
                    },
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus_handle,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                        entity.update(cx, |this, cx| this.paint_caret(window, cx));
                    },
                )
                .absolute()
                .inset_0(),
            );
        // The find field sits beside the editor, so the editor's keys don't reach what's typed
        // in it.
        div()
            .relative()
            .size_full()
            .child(editor)
            .children(self.find_field(cx))
            .children(self.render_menu(cx))
    }
}
