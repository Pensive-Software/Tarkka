//! A raised list of what each key does.

use gpui::{App, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, Shadow, Typeset, dp};

use crate::Kbd;

const WIDTH: Dp = dp(384.);

#[derive(IntoElement)]
pub struct KeyList {
    rows: Vec<(SharedString, Vec<SharedString>)>,
}

impl KeyList {
    /// Each row is what the keys do, then the keys, which each do it or a side of it.
    pub fn new(rows: impl IntoIterator<Item = (SharedString, Vec<SharedString>)>) -> Self {
        Self {
            rows: rows.into_iter().collect(),
        }
    }
}

impl RenderOnce for KeyList {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        div()
            .debug_selector(|| "key-list".into())
            .w(WIDTH)
            .px_3p5()
            .py_2()
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.control_outline)
            .bg(colors.surface_raised)
            .shadow(Shadow::Medium.layers(cx))
            .typeset(density.body)
            .text_color(colors.text)
            .occlude()
            .children(self.rows.into_iter().map(|(label, keys)| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(density.row_height)
                    .child(label)
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .children(keys.into_iter().map(|keys| Kbd::new(keys).bright(true))),
                    )
            }))
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("key_list", "gallery", || {
            let rows = [
                ("Next change, or the rest of a long one", vec!["Space"]),
                ("Back", vec!["Shift Space"]),
                ("Pick a line", vec!["↑", "↓"]),
            ]
            .map(|(label, keys)| (label.into(), keys.into_iter().map(Into::into).collect()));
            crate::Gallery::new("KeyList")
                .section(
                    "One key and several",
                    [("A few keys", KeyList::new(rows).into_any_element())],
                )
                .into_any_element()
        })
        .size(640., 280.),
    ]
}
