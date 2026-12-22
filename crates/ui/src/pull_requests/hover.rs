//! What shows under the part of the page the pointer is on.

use std::time::Duration;

use components::Tooltip;
use gpui::{Context, Div, Stateful, Task, Window, deferred, div, prelude::*};
use theme::{ActiveTheme, Dp, dp};

use super::{columns::Column, page::Page, row::RowId};
use crate::{clear_after, view_callback_with};

/// How long the reviews stay after the pointer leaves, to give it time to cross onto them.
const LINGER: Duration = Duration::from_millis(180);
/// A card opens above its row when there's less than this under the row.
const CARD_ROOM: Dp = dp(200.);

/// A part of the page that shows something under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    /// A column's heading, by its group.
    Heading(usize, Column),
    Unread(RowId),
    /// Its icon, when that's of a stack.
    Stack(RowId),
    /// Its place in the stack, where that's apart from the icon.
    StackPlace(RowId),
    Author(RowId),
    Title(RowId),
    Reviews(RowId),
    Conflict(RowId),
    Lines(RowId),
}

/// What the pointer is on.
pub(super) struct Hovered {
    spot: Spot,
    /// Whether its card opens above it.
    above: bool,
    /// Whether the pointer went on to the card itself.
    on_card: bool,
    leaving: Option<Task<()>>,
}

impl Page {
    /// `element`, which has to be positioned, showing `tip` under it while the pointer is on it.
    pub(super) fn tipped(
        &self,
        element: Stateful<Div>,
        spot: Spot,
        tip: impl IntoElement,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tip = self.shows(spot).map(|above| {
            let tip = placed(Tooltip::new(tip), above, cx);
            // The last columns are against the window's edge.
            match spot {
                Spot::Heading(..) | Spot::Conflict(_) | Spot::Lines(_) => tip.right_0(),
                _ => tip.left_0(),
            }
        });
        self.watched(element, spot, cx).children(tip)
    }

    /// `element`, telling the page when the pointer is on it.
    pub(super) fn watched(
        &self,
        element: Stateful<Div>,
        spot: Spot,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let point = view_callback_with(cx, move |page: &mut Self, on: bool, window, cx| {
            page.point_at(spot, on, window, cx)
        });
        element.on_hover(move |&on, window, cx| point(on, window, cx))
    }

    /// Whether `spot` shows its card, and whether that's above it.
    pub(super) fn shows(&self, spot: Spot) -> Option<bool> {
        let hovered = self.hovered.as_ref()?;
        (hovered.spot == spot).then_some(hovered.above)
    }

    /// Follows the pointer onto `spot`, or off it.
    fn point_at(&mut self, spot: Spot, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if on {
            let under_pointer = window.viewport_size().height - window.mouse_position().y;
            let needed = CARD_ROOM + Self::row_height(cx);
            self.hovered = Some(Hovered {
                spot,
                above: under_pointer < needed.to_pixels(window.rem_size()),
                on_card: false,
                leaving: None,
            });
        } else if self.shows(spot).is_some() {
            match spot {
                Spot::Reviews(_) => self.linger(cx),
                _ => self.hovered = None,
            }
        }
        cx.notify();
    }

    /// Follows the pointer onto the reviews under a row, or off them.
    pub(super) fn reach_card(&mut self, on_card: bool, cx: &mut Context<Self>) {
        if let Some(hovered) = &mut self.hovered {
            hovered.on_card = on_card;
            if !on_card {
                self.linger(cx);
            }
        }
    }

    /// Closes the reviews in a moment, unless the pointer has reached them by then.
    fn linger(&mut self, cx: &mut Context<Self>) {
        if let Some(hovered) = &mut self.hovered {
            hovered.leaving = Some(clear_after(
                LINGER,
                |page: &mut Self| {
                    page.hovered.take_if(|hovered| !hovered.on_card);
                },
                cx,
            ));
        }
    }

    /// Shows what the pointer on `spot` would.
    #[cfg(feature = "mocks")]
    pub(super) fn show_hovered(&mut self, spot: Spot) {
        if let Spot::Title(row) | Spot::Reviews(row) | Spot::Stack(row) = spot {
            self.hovered_row = Some(row);
        }
        self.hovered = Some(Hovered {
            spot,
            above: false,
            on_card: false,
            leaving: None,
        });
    }
}

/// `card` under what it's drawn in, or above it, over everything around.
pub(super) fn placed(card: impl IntoElement, above: bool, cx: &Context<Page>) -> Div {
    div()
        .absolute()
        // Cells set numbers in the code font, which isn't for sentences.
        .font_family(cx.theme().fonts.ui.clone())
        .map(|place| match above {
            true => place.bottom_full(),
            false => place.top_full(),
        })
        .child(deferred(card).priority(1))
}
