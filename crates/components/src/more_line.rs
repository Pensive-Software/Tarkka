//! Words in the middle of a line across what they're in, such as "Show 9 more lines", which show
//! or hide the rest of it.

use gpui::{App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, HAIRLINE, Typeset};

use crate::{Callback, OnClick as _, callback};

const GROUP: &str = "more-line";

#[derive(IntoElement)]
pub(crate) struct MoreLine {
    id: ElementId,
    label: SharedString,
    on_click: Option<Callback<()>>,
}

impl MoreLine {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            on_click: None,
        }
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }
}

impl RenderOnce for MoreLine {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let (text, line) = (colors.text_strong, colors.control_outline);
        let line = || {
            div()
                .flex_1()
                .h(HAIRLINE)
                .bg(colors.border)
                .group_hover(GROUP, |side| side.bg(line))
        };
        div()
            .id(self.id)
            .debug_selector(|| "more-line".into())
            .group(GROUP)
            .flex()
            .items_center()
            .gap_3()
            .w_full()
            .typeset(cx.density().small)
            .whitespace_nowrap()
            .text_color(colors.text_muted)
            .hover(|row| row.text_color(text))
            .on_click_callback(self.on_click)
            .child(line())
            .child(self.label)
            .child(line())
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use theme::dp;

    vec![
        mock::Mock::component("more_line", "gallery", || {
            let line = |line: MoreLine| div().w(dp(360.)).child(line).into_any_element();
            crate::Gallery::new("MoreLine")
                .section(
                    "States",
                    [
                        ("At rest", line(MoreLine::new("rest", "Show 9 more lines"))),
                        ("Opened", line(MoreLine::new("opened", "Show less"))),
                    ],
                )
                .into_any_element()
        })
        .size(820., 240.),
    ]
}
