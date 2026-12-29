//! What can be done with a thread, which shows while the pointer is on its card. Buttons with words,
//! or with icons where the words don't fit.

use gpui::{App, Div, ElementId, Window, canvas, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, dp};

use crate::{
    Button, ButtonStyle, Callback, IconButton, IconName, child_id,
    fade_text::{Edge, paint_fade},
};

/// The group that a card with offers is, whose pointer they wait for.
pub(super) const CARD: &str = "thread-card";
/// How far the text of a closed thread fades out before them.
const FADE: Dp = dp(28.);
/// How far they stand out over and under the line of a closed thread.
const OUT: Dp = dp(-1.);

#[derive(Clone)]
pub(crate) struct Offer {
    pub label: &'static str,
    pub icon: IconName,
    /// Whether the button with words has the icon too.
    pub always_icon: bool,
    pub handler: Callback<()>,
}

pub(crate) struct Offers {
    pub all: Vec<Offer>,
    /// Shows them without the pointer too.
    pub stay: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Look {
    Words,
    Icons,
}

impl Offers {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn draw(&self, id: &ElementId, look: Look) -> Div {
        self.wait(self.buttons(id, look))
    }

    fn buttons(&self, id: &ElementId, look: Look) -> Div {
        let buttons = self.all.iter().cloned().map(|offer| {
            let Offer {
                label,
                icon,
                always_icon,
                handler,
            } = offer;
            let id = child_id(id, label);
            let act = move |window: &mut Window, cx: &mut App| handler((), window, cx);
            match look {
                Look::Words => Button::new(id, label)
                    .style(ButtonStyle::Quiet)
                    .small()
                    .when(always_icon, |button| button.icon(icon))
                    .on_click(act)
                    .into_any_element(),
                Look::Icons => IconButton::new(id, icon)
                    .tooltip(label)
                    .on_click(act)
                    .into_any_element(),
            }
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .map(|row| match look {
                Look::Words => row.gap_2(),
                Look::Icons => row.gap_1(),
            })
            .children(buttons)
    }

    /// Over the end of a line, which fades out into `behind` before them.
    pub fn draw_over(&self, id: &ElementId, look: Look, behind: ColorRole, cx: &App) -> Div {
        let behind = behind(&cx.theme().colors);
        let fade = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| paint_fade(bounds, Edge::End, behind, window),
        );
        div()
            .absolute()
            .right_0()
            .top(OUT)
            .bottom(OUT)
            .flex()
            .child(fade.w(FADE).h_full())
            .child(
                div()
                    .flex()
                    .items_center()
                    .bg(behind)
                    .child(self.buttons(id, look)),
            )
            .map(|over| self.wait(over))
    }

    fn wait(&self, buttons: Div) -> Div {
        match self.stay {
            true => buttons,
            false => buttons
                .invisible()
                .group_hover(CARD, |buttons| buttons.visible()),
        }
    }
}
