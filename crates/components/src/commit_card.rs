//! The card that says which commit something is from: who wrote it and when, its message, and a
//! button that opens it.

use gpui::{App, ElementId, ScrollHandle, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, HAIRLINE, dp};

use crate::{
    Avatar, Button, ButtonStyle, Callback, IconName, callback, fade_text::scroll_fades,
    hover_card::hover_box,
};

const WIDTH: Dp = dp(400.);
/// Between it and the window's edges, in one too small for it.
const MARGIN: Dp = dp(8.);
/// A longer description scrolls, so the button stays in reach.
const DESCRIPTION_HEIGHT: Dp = dp(240.);

#[derive(IntoElement)]
pub struct CommitCard {
    by: SharedString,
    login: Option<SharedString>,
    when: SharedString,
    title: SharedString,
    description: Option<SharedString>,
    sha: SharedString,
    on_open: Option<Callback<()>>,
}

impl CommitCard {
    /// `sha` is as it shows on the button.
    pub fn new(sha: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            by: SharedString::default(),
            login: None,
            when: SharedString::default(),
            title: title.into(),
            description: None,
            sha: sha.into(),
            on_open: None,
        }
    }

    /// Who wrote it, with the login their picture is found by, and how long ago.
    pub fn written(
        mut self,
        by: impl Into<SharedString>,
        login: Option<SharedString>,
        when: impl Into<SharedString>,
    ) -> Self {
        self.by = by.into();
        self.login = login;
        self.when = when.into();
        self
    }

    pub fn description(mut self, description: Option<SharedString>) -> Self {
        self.description = description;
        self
    }

    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(callback(handler));
        self
    }
}

impl RenderOnce for CommitCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Another commit's description starts at its top.
        let scroll = ElementId::Name(self.sha.clone());
        let scroll = window.use_keyed_state(scroll, cx, |_, _| ScrollHandle::new());
        let scroll = scroll.read(cx);
        let colors = &cx.theme().colors;
        let margins = (MARGIN * 2.).to_pixels(window.rem_size());
        let room = window.viewport_size().map(|size| size - margins);
        let who = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(Avatar::new(self.by.clone()).login(self.login))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.text)
                    .child(self.by),
            )
            .child(div().text_color(colors.text_faint).child(self.when));
        let description = self.description.map(|description| {
            let description = div()
                .id("description")
                .min_h_0()
                .max_h(DESCRIPTION_HEIGHT)
                .overflow_y_scroll()
                .track_scroll(scroll)
                .text_color(colors.text_muted)
                .child(description);
            div()
                .relative()
                .flex()
                .flex_col()
                .min_h_0()
                .child(description)
                .child(scroll_fades(scroll, colors.surface_raised, dp(0.)))
        });
        let mut open = Button::new("open-commit", self.sha)
            .style(ButtonStyle::Outline)
            .icon(IconName::GitCommitHorizontal)
            .small();
        if let Some(handler) = self.on_open {
            open = open.on_click(move |window, cx| handler((), window, cx));
        }
        hover_box("commit-card", cx)
            .w(WIDTH)
            .max_w(room.width)
            .max_h(room.height)
            .child(who)
            .child(
                div()
                    .flex_none()
                    .text_color(colors.text_strong)
                    .child(self.title),
            )
            .children(description)
            .child(div().flex_none().h(HAIRLINE).bg(colors.border_subtle))
            .child(div().flex().flex_none().child(open))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
