//! Find in the editor's file: the query, where it matches in the text and in the removed lines
//! that show, and the field that floats over the code and steps through the matches.

use std::ops::Range;

use components::{Icon, IconButton, IconName};
use gpui::{
    App, Context, Entity, Focusable, Hsla, IntoElement, SharedString, Subscription, Window, div,
    prelude::*,
};
use model::DocumentSide;
use theme::{ActiveTheme, HAIRLINE, IconSize, Shadow, ThemeColors, Typeset, dp};

use super::{
    Editor,
    keys::{CloseFind, FIND_CONTEXT, FindNext, FindPrevious, OpenFind},
    rows::Row,
};
use crate::{
    text_editing::TextEditing,
    text_input::{Changed, TextInput},
    view_callback,
};

/// The open find field and what its query matches.
pub(super) struct Find {
    input: Entity<TextInput>,
    /// Where the query is in the text, in order.
    text: Vec<Range<usize>>,
    /// Where it is in the removed lines that show, in the order they show.
    removed: Vec<RemovedMatch>,
    /// Where typing a query looks on from: the cursor when the field opened, or the match last
    /// stepped to.
    origin: Found,
    /// The removed match last stepped to, which the editor is on while the cursor stays below it.
    on_removed: Option<RemovedMatch>,
    _typed: Subscription,
}

impl Find {
    /// Every match, top to bottom as they show.
    fn matches(&self) -> impl Iterator<Item = Found> + '_ {
        in_order(&self.text, &self.removed)
    }
}

/// A match in a removed line, which shows above the text line that starts at byte `before`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RemovedMatch {
    /// The line's index in the committed text.
    line: usize,
    before: usize,
    /// Where it is in the committed text.
    range: Range<usize>,
}

/// A match, or an empty place to look on from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Found {
    Text(Range<usize>),
    Removed(RemovedMatch),
}

impl Found {
    /// Where it starts among the matches as they show: by the text offset it shows at, removed
    /// lines above the text there, then by its own bytes.
    fn start(&self) -> (usize, bool, usize) {
        match self {
            Found::Text(range) => (range.start, true, range.start),
            Found::Removed(found) => (found.before, false, found.range.start),
        }
    }

    fn end(&self) -> (usize, bool, usize) {
        match self {
            Found::Text(range) => (range.end, true, range.end),
            Found::Removed(found) => (found.before, false, found.range.end),
        }
    }

    /// An empty place where it starts, which a step forward takes it from.
    fn collapsed(self) -> Found {
        match self {
            Found::Text(range) => Found::Text(range.start..range.start),
            Found::Removed(found) => Found::Removed(RemovedMatch {
                range: found.range.start..found.range.start,
                ..found
            }),
        }
    }
}

/// The text's matches and the removed lines', merged top to bottom as they show.
fn in_order<'a>(
    text: &'a [Range<usize>],
    removed: &'a [RemovedMatch],
) -> impl Iterator<Item = Found> + 'a {
    let mut text = text.iter().cloned().map(Found::Text).peekable();
    let mut removed = removed.iter().cloned().map(Found::Removed).peekable();
    std::iter::from_fn(move || match (text.peek(), removed.peek()) {
        (Some(in_text), Some(in_removed)) if in_removed.start() < in_text.start() => removed.next(),
        (Some(_), _) => text.next(),
        (None, _) => removed.next(),
    })
}

/// Where `query` is in `text`, in order and apart. Capitals in the text match a query that has
/// none, and a query with one matches only as it's written.
fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let folded;
    let text = if query.chars().any(char::is_uppercase) {
        text
    } else {
        // Only ASCII, which keeps every byte where it was.
        folded = text.to_ascii_lowercase();
        &folded
    };
    let found = text.match_indices(query);
    found.map(|(start, _)| start..start + query.len()).collect()
}

/// The match to step to from `from`: the next one after it, or the one before it, going around
/// at either end.
fn step(matches: &[Found], from: &Found, forward: bool) -> Option<Found> {
    let found = if forward {
        let after = matches.iter().find(|found| found.start() >= from.end());
        after.or(matches.first())
    } else {
        let before = matches
            .iter()
            .rev()
            .find(|found| found.end() <= from.start());
        before.or(matches.last())
    };
    found.cloned()
}

impl Editor {
    /// Opens the find field on the selected text, or on the query it had, and focuses it with
    /// the query selected to type over.
    pub(super) fn open_find(&mut self, _: &OpenFind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.text(cx) else {
            return;
        };
        let selected = text.byte_slice(self.selection.range.clone()).to_string();
        let origin = self.find_here().collapsed();
        let find = self.find.get_or_insert_with(|| {
            let input = cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder("Find", cx);
                input
            });
            Find {
                _typed: cx.subscribe(&input, |editor, _, _: &Changed, cx| editor.find_typed(cx)),
                input,
                text: Vec::new(),
                removed: Vec::new(),
                origin: origin.clone(),
                on_removed: None,
            }
        });
        find.origin = origin;
        let input = find.input.clone();
        input.update(cx, |input, cx| {
            if !selected.is_empty() && !selected.contains('\n') {
                input.set_text(selected, cx);
            }
            input.select_all(window, cx);
        });
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Closes the find field and goes back to the text, with the match still selected. Without
    /// an open field, Escape is someone else's.
    pub(super) fn close_find(
        &mut self,
        _: &CloseFind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find.take().is_none() {
            return cx.propagate();
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.find_step(true, cx);
    }

    pub(super) fn find_previous(
        &mut self,
        _: &FindPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find_step(false, cx);
    }

    fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        let matches: Vec<_> = find.matches().collect();
        let Some(found) = step(&matches, &self.find_here(), forward) else {
            return;
        };
        if let Some(find) = &mut self.find {
            find.origin = found.clone().collapsed();
        }
        self.select_match(found, cx);
    }

    /// Searches for the query as it's typed, and selects its first match from where the search
    /// started.
    fn find_typed(&mut self, cx: &mut Context<Self>) {
        self.search(cx);
        let Some(find) = &self.find else {
            return;
        };
        let matches: Vec<_> = find.matches().collect();
        if let Some(found) = step(&matches, &find.origin, true) {
            self.select_match(found, cx);
        }
    }

    /// Finds the query's matches again, as the text changing under an open field needs.
    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        let query = find.input.read(cx).text().clone();
        let found = self.text(cx).map(|text| {
            let mut found = matches(&text.to_string(), &query);
            // A match in a conflict's line that doesn't show has nothing to select.
            found.retain(|found| !self.reaches_marker(found, cx));
            found
        });
        if let Some(find) = &mut self.find {
            find.text = found.unwrap_or_default();
        }
        self.search_removed(cx);
    }

    /// Finds the query in the removed lines the rows show, as the rows changing needs. Each
    /// removed line shows above the first text line after it, or above the end of the text.
    pub(super) fn search_removed(&mut self, cx: &mut Context<Self>) {
        let (Some(find), Some(document)) = (&mut self.find, &self.document) else {
            return;
        };
        let query = find.input.read(cx).text().clone();
        let document = document.read(cx);
        let text = document.text();
        let mut before = text.len_bytes();
        let mut found = Vec::new();
        for row in self.rows.iter().rev() {
            let line = match row {
                Row::Removed { line, .. } => {
                    let start = document
                        .base_line_range(*line)
                        .map_or(0, |range| range.start);
                    let on_line = matches(document.base_line(*line), &query);
                    found.extend(on_line.into_iter().rev().map(|range| RemovedMatch {
                        line: *line,
                        before,
                        range: start + range.start..start + range.end,
                    }));
                    continue;
                }
                Row::Fold { lines, .. } => lines.start,
                row => match row.text_line() {
                    Some(line) => line,
                    None => continue,
                },
            };
            before = text.line_to_byte(line);
        }
        found.reverse();
        find.removed = found;
        cx.notify();
    }

    /// Selects `found` and scrolls to it, opening a fold over it. A removed line has nothing to
    /// select, so the cursor goes to the start of the text line under it.
    fn select_match(&mut self, found: Found, cx: &mut Context<Self>) {
        let (selected, removed) = match found {
            Found::Text(range) => (range, None),
            Found::Removed(found) => (found.before..found.before, Some(found)),
        };
        self.selection.select(selected);
        self.goal_column = None;
        if let Some(find) = &mut self.find {
            find.on_removed = removed.clone();
        }
        self.cursor_moved(cx);
        let row = removed.and_then(|found| {
            let shows = |row: &Row| matches!(row, Row::Removed { line, .. } if *line == found.line);
            self.rows.iter().position(shows)
        });
        if let Some(row) = row {
            self.list.scroll_to_reveal_item(row);
        }
    }

    /// The match the editor is on, or else where it is: the removed match last stepped to while
    /// the cursor stays below it, or the selection.
    fn find_here(&self) -> Found {
        let on_removed = self.find.as_ref().and_then(|find| find.on_removed.as_ref());
        match on_removed {
            Some(found) if self.selection.range == (found.before..found.before) => {
                Found::Removed(found.clone())
            }
            _ => Found::Text(self.selection.range.clone()),
        }
    }

    /// The fills behind find's matches in `bytes`, a line of the text, or of the committed text
    /// for a removed line. The current match is the selection, which paints itself in the text
    /// and takes its color in a removed line.
    pub(super) fn find_fills(
        &self,
        side: DocumentSide,
        bytes: &Range<usize>,
        colors: &ThemeColors,
    ) -> Vec<(Range<usize>, Hsla)> {
        let Some(find) = &self.find else {
            return Vec::new();
        };
        match side {
            DocumentSide::New => {
                let first = find.text.partition_point(|found| found.end <= bytes.start);
                find.text[first..]
                    .iter()
                    .take_while(|found| found.start < bytes.end)
                    .filter(|found| **found != self.selection.range)
                    .map(|found| (found.clone(), colors.find_match))
                    .collect()
            }
            DocumentSide::Base => {
                let here = self.find_here();
                let first = find
                    .removed
                    .partition_point(|found| found.range.end <= bytes.start);
                find.removed[first..]
                    .iter()
                    .take_while(|found| found.range.start < bytes.end)
                    .map(|found| {
                        let current = matches!(&here, Found::Removed(here) if here == found);
                        let color = if current {
                            colors.selection
                        } else {
                            colors.find_match
                        };
                        (found.range.clone(), color)
                    })
                    .collect()
            }
        }
    }

    /// Opens the find field on `query`, as typing it there does.
    #[cfg(feature = "mocks")]
    pub(super) fn find_text(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(&OpenFind, window, cx);
        if let Some(find) = &self.find {
            let input = find.input.clone();
            input.update(cx, |input, cx| input.set_text(query.to_string(), cx));
        }
        // At once, so a mock can step on from there.
        self.find_typed(cx);
    }

    /// Which match is selected and how many there are, as the field says it.
    pub(super) fn find_count(&self, find: &Find, cx: &App) -> Option<SharedString> {
        if find.input.read(cx).text().is_empty() {
            return None;
        }
        let count = find.text.len() + find.removed.len();
        let here = self.find_here();
        let current = find.matches().position(|found| found == here);
        Some(match (current, count) {
            (_, 0) => "No matches".into(),
            (Some(current), _) => format!("{} of {count}", current + 1).into(),
            (None, 1) => "1 match".into(),
            (None, _) => format!("{count} matches").into(),
        })
    }

    /// The find field, floating over the code's top right corner, when it's open.
    pub(super) fn find_field(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let find = self.find.as_ref()?;
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let button = |id: &'static str, icon| IconButton::new(id, icon).size(dp(22.));
        Some(
            div()
                .id("find")
                .key_context(FIND_CONTEXT)
                .on_action(cx.listener(Self::open_find))
                .on_action(cx.listener(Self::find_next))
                .on_action(cx.listener(Self::find_previous))
                .on_action(cx.listener(Self::close_find))
                .occlude()
                .absolute()
                .top(dp(8.))
                .right(dp(16.))
                .w(dp(320.))
                .h(density.row_height + dp(4.))
                .flex()
                .items_center()
                .gap(dp(7.))
                .pl(dp(10.))
                .pr(dp(6.))
                .rounded(density.radius_lg)
                .border_1()
                .border_color(colors.border)
                .bg(colors.surface_raised)
                .shadow(Shadow::Medium.layers(cx))
                .font_family(theme.fonts.ui.clone())
                .typeset(density.body)
                .text_color(colors.text_strong)
                .child(
                    Icon::new(IconName::Search)
                        .size(IconSize::Medium)
                        .color(colors.text_faint),
                )
                .child(div().flex_1().min_w_0().child(find.input.clone()))
                .children(self.find_count(find, cx).map(|count| {
                    div()
                        .flex_none()
                        .typeset(density.small)
                        .text_color(colors.text_faint)
                        .child(count)
                }))
                .child(div().flex_none().w(HAIRLINE).h(dp(14.)).bg(colors.border))
                .child(
                    button("find-previous", IconName::ChevronUp)
                        .tooltip("Previous match")
                        .on_click(view_callback(cx, |editor: &mut Self, _, cx| {
                            editor.find_step(false, cx)
                        })),
                )
                .child(
                    button("find-next", IconName::ChevronDown)
                        .tooltip("Next match")
                        .on_click(view_callback(cx, |editor: &mut Self, _, cx| {
                            editor.find_step(true, cx)
                        })),
                )
                .child(
                    button("find-close", IconName::X)
                        .tooltip("Close")
                        .on_click(view_callback(cx, |editor: &mut Self, window, cx| {
                            editor.close_find(&CloseFind, window, cx)
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_without_capitals_matches_any_case_and_one_with_them_only_its_own() {
        let text = "Row row ROW é Row";
        assert_eq!(matches(text, "row"), [0..3, 4..7, 8..11, 15..18]);
        assert_eq!(matches(text, "Row"), [0..3, 15..18]);
        assert!(matches(text, "").is_empty());
        // Matches don't overlap.
        assert_eq!(matches("aaaa", "aa"), [0..2, 2..4]);
    }

    #[test]
    fn stepping_goes_around_at_both_ends() {
        let text = Found::Text;
        let matches = [text(2..4), text(8..10), text(20..22)];
        assert_eq!(step(&matches, &text(2..4), true), Some(text(8..10)));
        assert_eq!(step(&matches, &text(20..22), true), Some(text(2..4)));
        assert_eq!(step(&matches, &text(2..4), false), Some(text(20..22)));
        assert_eq!(step(&matches, &text(8..10), false), Some(text(2..4)));
        // A bare cursor at a match's start takes that match, and one inside it the next.
        assert_eq!(step(&matches, &text(8..8), true), Some(text(8..10)));
        assert_eq!(step(&matches, &text(9..9), true), Some(text(20..22)));
        assert_eq!(step(&[], &text(0..0), true), None);
    }

    /// Matches in two removed lines that show above the text line at byte 10, between matches
    /// on the lines above and below.
    fn around_removed_lines() -> (Vec<Range<usize>>, Vec<RemovedMatch>) {
        let removed = |line, range| RemovedMatch {
            line,
            before: 10,
            range,
        };
        (
            vec![2..4, 10..12],
            vec![removed(1, 6..8), removed(2, 12..14)],
        )
    }

    #[test]
    fn a_removed_lines_matches_come_in_order_above_the_text_under_it() {
        let (text, removed) = around_removed_lines();
        let order: Vec<_> = in_order(&text, &removed).collect();
        assert_eq!(
            order,
            [
                Found::Text(2..4),
                Found::Removed(removed[0].clone()),
                Found::Removed(removed[1].clone()),
                Found::Text(10..12),
            ]
        );
    }

    #[test]
    fn stepping_passes_through_removed_lines() {
        let (text, removed) = around_removed_lines();
        let matches: Vec<_> = in_order(&text, &removed).collect();
        let [first, upper, lower, last] = matches.clone().try_into().unwrap();
        assert_eq!(step(&matches, &first, true), Some(upper.clone()));
        assert_eq!(step(&matches, &upper, true), Some(lower.clone()));
        assert_eq!(step(&matches, &lower, true), Some(last.clone()));
        assert_eq!(step(&matches, &last, false), Some(lower.clone()));
        assert_eq!(step(&matches, &upper, false), Some(first));
        // A cursor at the start of the line under the removed lines is past them.
        let cursor = Found::Text(10..10);
        assert_eq!(step(&matches, &cursor, true), Some(last));
        assert_eq!(step(&matches, &cursor, false), Some(lower.clone()));
        // Typing again from a removed match finds it again.
        assert_eq!(
            step(&matches, &upper.clone().collapsed(), true),
            Some(upper)
        );
    }
}
