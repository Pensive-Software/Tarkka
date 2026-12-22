//! The columns after the title: how wide each was dragged, and the line of headings over them.

use std::{cell::Cell, rc::Rc};

use components::{Icon, IconName, ResizeHandle, ReviewMark};
use gpui::{AnyElement, Context, Div, SharedString, Stateful, canvas, div, prelude::*};
use strum::VariantArray;
use theme::{ActiveTheme, Density, Dp, IconSize, TextSize, Typeset, dp};

use super::{
    hover::Spot,
    page::{Page, Sort},
    row::{NARROWEST_TITLE, cell, draft_icon, has_two_lines},
};
use crate::view_callback_with;

/// How wide the column is that takes the place of Checks and Review where a file is why a pull
/// request is recommended.
pub(super) const FILE: Dp = dp(190.);
/// The widest a column drags to.
const WIDEST: Dp = dp(240.);

#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub(super) enum Column {
    Checks,
    Review,
    Lines,
    Updated,
}

impl Column {
    fn name(self) -> &'static str {
        match self {
            Self::Checks => "CI",
            Self::Review => "Review",
            Self::Lines => "Lines",
            Self::Updated => "Updated",
        }
    }

    /// Stands in for the name where it doesn't fit.
    fn icon(self) -> IconName {
        match self {
            Self::Checks => IconName::CircleCheck,
            Self::Review => IconName::MessageSquare,
            Self::Lines => IconName::FileDiff,
            Self::Updated => IconName::Clock,
        }
    }

    /// The narrowest its name fits in.
    fn named_from(self) -> Dp {
        match self {
            Self::Checks => dp(40.),
            Self::Review => dp(70.),
            Self::Lines => dp(58.),
            Self::Updated => dp(74.),
        }
    }

    fn sort(self) -> Option<Sort> {
        match self {
            Self::Checks | Self::Review => None,
            Self::Lines => Some(Sort::Lines),
            Self::Updated => Some(Sort::Updated),
        }
    }
}

/// How wide each column is. One nobody dragged follows the window and the density.
#[derive(Default)]
pub(super) struct Columns {
    dragged: [Option<Dp>; Column::VARIANTS.len()],
    fit: Fit,
}

/// How much room there is for the columns nobody dragged, and how large their text is.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Fit {
    /// Whether the window has room for Review to say more than its mark.
    wide: bool,
    /// Whether rows have two lines, in the larger text.
    two_lines: bool,
}

impl Fit {
    /// The narrowest window with room for every column in full.
    const WIDE: Dp = dp(1200.);

    pub fn of(window: Dp, density: &Density) -> Self {
        Self {
            wide: window >= Self::WIDE,
            two_lines: has_two_lines(density),
        }
    }

    fn width(self, column: Column) -> Dp {
        let widths = match (self.two_lines, self.wide) {
            (true, true) => [100., 176., 144., 90.],
            (true, false) => [88., 70., 134., 78.],
            (false, true) => [84., 152., 126., 78.],
            (false, false) => [80., 70., 122., 76.],
        };
        dp(widths[column as usize])
    }

    /// The narrowest a Review column says what its mark means in words.
    fn worded_from(self) -> Dp {
        match self.two_lines {
            true => dp(160.),
            false => dp(142.),
        }
    }
}

impl Columns {
    const NARROWEST: Dp = dp(34.);

    pub fn fit(&mut self, fit: Fit) {
        self.fit = fit;
    }

    pub fn width(&self, column: Column) -> Dp {
        self.dragged[column as usize].unwrap_or(self.fit.width(column))
    }

    /// Whether Review says what its mark means in words.
    pub fn words_reviews(&self) -> bool {
        self.width(Column::Review) >= self.fit.worded_from()
    }

    fn drag(&mut self, column: Column, width: Dp) {
        self.dragged[column as usize] = Some(width.max(Self::NARROWEST).min(WIDEST));
    }

    fn reset(&mut self, column: Column) {
        self.dragged[column as usize] = None;
    }
}

impl Page {
    /// The headings after `first`, which fills the title's. With `shares_files`, one for the file
    /// stands where Checks and Review do.
    pub(super) fn headings(
        &self,
        group: usize,
        first: impl IntoElement,
        shares_files: bool,
        cx: &Context<Self>,
    ) -> Div {
        let colors = &cx.theme().colors;
        let columns = match shares_files {
            true => &[Column::Lines, Column::Updated],
            false => Column::VARIANTS,
        };
        // Widening a column narrows the title. Once that can't get narrower the edge would stay put
        // under the pointer, and each move would widen the column again.
        let spare = Rc::new(Cell::new(Dp::default()));
        let measure = {
            let spare = spare.clone();
            canvas(
                move |title, window, _| {
                    let title = Dp::from_pixels(title.size.width, window.rem_size());
                    spare.set((title - NARROWEST_TITLE).max(dp(0.)));
                },
                |_, (), _, _| {},
            )
        };
        // Each handle is on the edge before its column, so dragging it left widens the column.
        let handle = |index: usize| {
            let column = *columns.get(index)?;
            let shown = self.columns.width(column);
            let id = SharedString::from(format!("{}-{group}", column.name()));
            let spare = spare.clone();
            let handle = ResizeHandle::new(id)
                .on_resize(view_callback_with(
                    cx,
                    move |page: &mut Self, past, window, cx| {
                        let past = Dp::from_pixels(past, window.rem_size());
                        page.columns.drag(column, shown - past.max(-spare.get()));
                        cx.notify();
                    },
                ))
                .on_reset(crate::view_callback(cx, move |page: &mut Self, _, cx| {
                    page.columns.reset(column);
                    cx.notify();
                }));
            Some(handle)
        };
        let title = div()
            .relative()
            .flex()
            .flex_1()
            .min_w(NARROWEST_TITLE)
            .h_full()
            .items_center()
            .child(first)
            .child(measure.absolute().size_full())
            .when(!shares_files, |title| title.children(handle(0)));
        let file = shares_files.then(|| {
            cell(FILE, cx)
                .relative()
                .child("File you both changed")
                .children(handle(0))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .overflow_hidden()
            .bg(colors.surface_panel)
            .typeset(heading_text(cx.density()))
            .text_color(colors.text_muted)
            .child(title)
            .children(file)
            .children(columns.iter().enumerate().map(|(index, &column)| {
                self.heading(group, column, cx).children(handle(index + 1))
            }))
    }

    fn heading(&self, group: usize, column: Column, cx: &Context<Self>) -> Stateful<Div> {
        let colors = &cx.theme().colors;
        let width = self.columns.width(column);
        let named = width >= column.named_from();
        let sorted = column.sort().filter(|_| !self.lists_groups(cx));
        let color = if sorted == Some(self.sort) {
            colors.text_strong
        } else {
            colors.text_muted
        };
        let spot = Spot::Heading(group, column);
        let tip: Option<AnyElement> = match column {
            Column::Review => Some(review_legend(cx).into_any_element()),
            _ if !named => Some(column.name().into_any_element()),
            _ => None,
        };
        let cell = cell(width, cx)
            .id(("heading", group * Column::VARIANTS.len() + column as usize))
            .relative()
            .border_color(colors.border)
            .text_color(color)
            .child(match named {
                true => column.name().into_any_element(),
                false => Icon::new(column.icon())
                    .size(IconSize::Small)
                    .color(color)
                    .into_any_element(),
            })
            .when_some(sorted, |cell, sort| {
                cell.cursor_pointer()
                    .on_click(cx.listener(move |page, _, _, cx| page.sort_by(sort, cx)))
            });
        match tip {
            Some(tip) => self.tipped(cell, spot, tip, cx),
            None => cell,
        }
    }
}

fn heading_text(density: &Density) -> TextSize {
    match has_two_lines(density) {
        true => density.small,
        false => density.label,
    }
}

/// What each mark in the Review column means.
fn review_legend(cx: &Context<Page>) -> Div {
    let colors = &cx.theme().colors;
    let marks = [
        (ReviewMark::Approved, ReviewMark::Approved.name()),
        (
            ReviewMark::ChangesRequested,
            ReviewMark::ChangesRequested.name(),
        ),
        (ReviewMark::Commented, "Reviewed, no decision"),
    ];
    let marks = marks.map(|(mark, meaning)| (mark.icon(colors), meaning));
    let lines = marks.into_iter().chain([(draft_icon(colors), "Draft")]);
    let lines = lines.map(|(mark, meaning)| {
        let icon = div().flex().justify_center().w(dp(18.));
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(icon.child(mark))
            .child(meaning)
    });
    div().flex().flex_col().gap_1p5().py_1().children(lines)
}

#[cfg(test)]
mod tests;
