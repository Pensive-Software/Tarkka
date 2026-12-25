use gpui::{App, Window, div, prelude::*};
use theme::{ActiveTheme, dp};

use super::ResizeHandle;

impl ResizeHandle {
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }
}

/// A stand-in panel with a handle on its right edge, or its bottom one.
#[derive(IntoElement)]
struct MockPanel {
    bottom: bool,
    lit: bool,
}

impl RenderOnce for MockPanel {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let handle = ResizeHandle::new("handle").lit(self.lit);
        div()
            .relative()
            .w(dp(160.))
            .h(dp(96.))
            .border_color(colors.border_subtle)
            .bg(colors.surface_panel)
            .map(|panel| match self.bottom {
                true => panel.border_b_1().child(handle.bottom()),
                false => panel.border_r_1().child(handle),
            })
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("resize_handle", "gallery", || {
            let panels = |bottom| {
                [("At rest", false), ("Lit", true)]
                    .map(|(label, lit)| (label, MockPanel { bottom, lit }.into_any_element()))
            };
            crate::Gallery::new("ResizeHandle")
                .section("Right edge", panels(false))
                .section("Bottom edge", panels(true))
                .into_any_element()
        })
        .size(480., 420.),
    ]
}
