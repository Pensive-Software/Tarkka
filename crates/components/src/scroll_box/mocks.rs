use gpui::{App, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, Typeset as _, dp};

use super::ScrollBox;

impl ScrollBox {
    /// Draws it as if the pointer were on it.
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    /// How far along it starts.
    pub fn scrolled(mut self, scrolled: Dp) -> Self {
        self.scrolled = scrolled;
        self
    }
}

#[derive(IntoElement)]
struct Sample(&'static str);

impl RenderOnce for Sample {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .px_3()
            .py(dp(7.))
            .font_family(cx.theme().fonts.code.clone())
            .typeset(cx.density().code)
            .whitespace_nowrap()
            .child(self.0)
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("scroll_box", "gallery", || {
            const WIDE: &str =
                "let holds = timetable.sailings().filter(|sailing| sailing.waits_for(&train));";
            let sample = |id: &'static str, text| ScrollBox::new(id, Sample(text));
            let boxed = |content: ScrollBox| div().w(dp(360.)).flex().child(content);
            crate::Gallery::new("ScrollBox")
                .section(
                    "At rest",
                    [
                        ("Fits", boxed(sample("fits", "let hold = 3;"))),
                        (
                            "No wider than it has to be",
                            boxed(sample("snug", "3").fits()),
                        ),
                        ("Wider", boxed(sample("wide", WIDE))),
                        ("Partway", boxed(sample("partway", WIDE).scrolled(dp(120.)))),
                        ("At its end", boxed(sample("end", WIDE).scrolled(dp(2000.)))),
                    ]
                    .map(|(label, item)| (label, item.into_any_element())),
                )
                .section(
                    "With the pointer on it",
                    [
                        (
                            "Wider",
                            boxed(
                                sample("wide-hovered", WIDE)
                                    .scrolled(dp(120.))
                                    .hovered(true),
                            ),
                        ),
                        (
                            "A corner and a title",
                            boxed(
                                sample("corner", "let hold = 3;")
                                    .title(div().px_3().child("A title"))
                                    .corner(crate::IconButton::new("copy", crate::IconName::Copy))
                                    .hovered(true),
                            ),
                        ),
                    ]
                    .map(|(label, item)| (label, item.into_any_element())),
                )
                .into_any_element()
        })
        .size(820., 540.),
    ]
}
