//! The list beside the settings rail: rows on a guide line, some nested under the row above, with
//! the current row highlighted and the highlight sliding when it changes.

use std::{ops::Range, rc::Rc, time::Duration};

use gpui::{
    Animation, AnimationExt, App, ElementId, FontWeight, HighlightStyle, SharedString, StyledText,
    Window, div, ease_out_quint, prelude::*,
};
use theme::{ActiveTheme, Dp, HAIRLINE, Typeset, dp};

use crate::Callback;

/// How long the highlight takes to reach a new page.
const SLIDE: Duration = Duration::from_millis(150);
/// Where the guide runs, from a row's left edge.
const GUIDE: Dp = dp(10.);
/// Where a label starts, past the guide.
const LABEL: Dp = dp(22.);
/// How much further a nested row's label starts.
const NESTED: Dp = dp(12.);

/// One row of the list.
pub struct NavItem {
    pub label: SharedString,
    /// Byte ranges of `label` that matched a search.
    pub matches: Vec<Range<usize>>,
    /// Whether the row sits under the nearest row above that isn't nested.
    pub nested: bool,
}

impl NavItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            matches: Vec::new(),
            nested: false,
        }
    }

    pub fn nested(mut self) -> Self {
        self.nested = true;
        self
    }
}

#[derive(IntoElement)]
pub struct NavList {
    id: ElementId,
    items: Vec<NavItem>,
    selected: Option<usize>,
    /// The row the highlight slides from, when the selection just changed.
    previous: Option<usize>,
    hovered: Option<usize>,
    on_select: Option<Callback<usize>>,
}

impl NavList {
    pub fn new(id: impl Into<ElementId>, items: Vec<NavItem>) -> Self {
        Self {
            id: id.into(),
            items,
            selected: None,
            previous: None,
            hovered: None,
            on_select: None,
        }
    }

    pub fn selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    /// Slides the highlight from `previous` to the selected row.
    pub fn previous(mut self, previous: Option<usize>) -> Self {
        self.previous = previous;
        self
    }

    /// Shows the hover state without a pointer, for mocks.
    pub fn hovered(mut self, hovered: Option<usize>) -> Self {
        self.hovered = hovered;
        self
    }

    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for NavList {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let height = density.row_height;
        let guide = |color| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(GUIDE)
                .w(HAIRLINE)
                .bg(color)
        };
        let highlight = self.selected.map(|to| {
            let top = move |index: usize| height * index as f32;
            let highlight = div()
                .absolute()
                .left_0()
                .right_0()
                .h(height)
                .rounded(density.radius_md)
                .bg(colors.surface_selected)
                .child(guide(colors.text_strong));
            match self.previous.filter(|from| *from != to) {
                Some(from) => highlight
                    .with_animation(
                        ("highlight", from * 1000 + to),
                        Animation::new(SLIDE).with_easing(ease_out_quint()),
                        move |highlight, delta| {
                            highlight.top(top(from) + (top(to) - top(from)) * delta)
                        },
                    )
                    .into_any_element(),
                None => highlight.top(top(to)).into_any_element(),
            }
        });
        let match_style = HighlightStyle {
            color: Some(colors.accent_fg),
            ..Default::default()
        };
        // The row a selected nested row sits under reads as current too.
        let parent = self
            .selected
            .filter(|selected| self.items.get(*selected).is_some_and(|item| item.nested))
            .and_then(|selected| self.items[..selected].iter().rposition(|item| !item.nested));
        let rows = self.items.into_iter().enumerate().map(|(index, item)| {
            let selected = self.selected == Some(index);
            let on_select = self.on_select.clone();
            div()
                .id(index)
                .relative()
                .flex()
                .items_center()
                .h(height)
                .pl(if item.nested { LABEL + NESTED } else { LABEL })
                .pr_2p5()
                .rounded(density.radius_md)
                .when(selected, |row| {
                    let label = item.label.clone();
                    row.debug_selector(move || format!("selected:{label}"))
                })
                .when(!selected, |row| {
                    row.child(guide(colors.border_subtle))
                        .when(self.hovered == Some(index), |row| {
                            row.bg(colors.surface_raised)
                        })
                        .hover(|row| row.bg(colors.surface_raised))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .typeset(density.body)
                        .when(!item.nested, |label| label.font_weight(FontWeight::MEDIUM))
                        .text_color(if selected || parent == Some(index) {
                            colors.text_strong
                        } else if item.nested {
                            colors.text_muted
                        } else {
                            colors.text
                        })
                        .child(StyledText::new(item.label).with_highlights(
                            item.matches.into_iter().map(|range| (range, match_style)),
                        )),
                )
                .when_some(on_select, |row, handler| {
                    row.on_click(move |_, window, cx| handler(index, window, cx))
                })
        });
        div()
            .id(self.id)
            .relative()
            .flex()
            .flex_col()
            .mx_2()
            .children(highlight)
            .children(rows)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use gpui::AnyElement;

    fn list(selected: Option<usize>, hovered: Option<usize>) -> AnyElement {
        div()
            .w(dp(228.))
            .child(
                NavList::new("pages", ["Theme", "Size", "Fonts"].map(NavItem::new).into())
                    .selected(selected)
                    .hovered(hovered),
            )
            .into_any_element()
    }
    fn nested() -> AnyElement {
        div()
            .w(dp(228.))
            .child(
                NavList::new(
                    "nested",
                    vec![
                        NavItem::new("Theme"),
                        NavItem::new("Size"),
                        NavItem::new("Density").nested(),
                        NavItem::new("Zoom").nested(),
                        NavItem::new("Fonts"),
                    ],
                )
                .selected(Some(3)),
            )
            .into_any_element()
    }
    fn results() -> AnyElement {
        let hit = |label: &str, matched: Range<usize>| NavItem {
            label: label.to_string().into(),
            matches: vec![matched],
            nested: true,
        };
        div()
            .w(dp(228.))
            .child(NavList::new(
                "results",
                vec![
                    NavItem::new("Command palette › Tabs"),
                    hit("Show tabs", 0..4),
                    NavItem::new("Notices › Toasts"),
                    hit("Toast duration", 0..5),
                ],
            ))
            .into_any_element()
    }

    vec![
        mock::Mock::component("nav_list", "gallery", || {
            crate::Gallery::new("NavList")
                .section(
                    "States",
                    [
                        ("Size selected", list(Some(1), None)),
                        ("Hovering Fonts", list(Some(0), Some(2))),
                        ("A nested row selected", nested()),
                        ("Search results", results()),
                    ],
                )
                .into_any_element()
        })
        .size(1040., 300.),
    ]
}
