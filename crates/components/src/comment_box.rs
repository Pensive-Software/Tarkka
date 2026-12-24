//! Where a comment on some lines is written, under the last of them, with buttons that take in
//! more of the lines around.

use gpui::{AnyElement, App, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, Typeset, dp};

use crate::{
    Button, ButtonRow, ButtonStyle, Callback, DiffRow, callback,
    comment_card::{RIGHT, WIDEST, width_inside},
};

const ABOVE: Dp = dp(4.);
const BELOW: Dp = dp(8.);
const PADDING: Dp = dp(10.);
const BETWEEN: Dp = dp(8.);
/// Around the text in its field.
const FIELD: Dp = dp(7.);

#[derive(IntoElement)]
pub struct CommentBox {
    lines: SharedString,
    input: AnyElement,
    width: Pixels,
    focused: bool,
    keys: [Option<SharedString>; 2],
    on_above: Option<Callback<()>>,
    on_below: Option<Callback<()>>,
    on_cancel: Option<Callback<()>>,
    on_add: Option<Callback<()>>,
}

impl CommentBox {
    /// How many rows `input` should show.
    pub const ROWS: usize = 3;

    /// `lines` says which lines it's on, such as "Line 12", `input` takes the text, and the page
    /// is `width` wide.
    pub fn new(lines: impl Into<SharedString>, input: impl IntoElement, width: Pixels) -> Self {
        Self {
            lines: lines.into(),
            input: input.into_any_element(),
            width,
            focused: false,
            keys: [None, None],
            on_above: None,
            on_below: None,
            on_cancel: None,
            on_add: None,
        }
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// The keys that cancel and that add the comment.
    pub fn keys(mut self, cancel: Option<SharedString>, add: Option<SharedString>) -> Self {
        self.keys = [cancel, add];
        self
    }

    /// Takes in the line above, or the one below.
    pub fn on_grow(
        mut self,
        above: impl Fn(&mut Window, &mut App) + 'static,
        below: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_above = Some(callback(above));
        self.on_below = Some(callback(below));
        self
    }

    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(callback(handler));
        self
    }

    pub fn on_add(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_add = Some(callback(handler));
        self
    }
}

impl RenderOnce for CommentBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let inside = width_inside(self.width, window) - (PADDING * 2.).to_pixels(window.rem_size());
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let button = |id: &'static str, label: &'static str, handler: Option<Callback<()>>| {
            Button::new(id, label).when_some(handler, |button, handler| {
                button.on_click(move |window, cx| handler((), window, cx))
            })
        };
        let [cancel, add] = self.keys;
        div()
            .pt(ABOVE)
            .pb(BELOW)
            .pl(DiffRow::CONTENT_START)
            .pr(RIGHT)
            .font_family(theme.fonts.ui.clone())
            .typeset(density.body)
            .whitespace_nowrap()
            .child(
                div()
                    .debug_selector(|| "comment-box".into())
                    .flex()
                    .flex_col()
                    .gap(BETWEEN)
                    .max_w(WIDEST)
                    .p(PADDING)
                    .rounded(density.radius_md)
                    .border_1()
                    .border_color(colors.control_outline)
                    .bg(colors.surface_app)
                    // A click in it is for writing, not for the lines around it.
                    .occlude()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(div().text_color(colors.text_strong).child(self.lines))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(button("line-above", "Add line above", self.on_above))
                                    .child(button("line-below", "Add line below", self.on_below)),
                            ),
                    )
                    .child(
                        div()
                            .px_2()
                            .py(FIELD)
                            .rounded(density.radius_md)
                            .border_1()
                            .border_color(match self.focused {
                                true => colors.border_focus,
                                false => colors.border,
                            })
                            .text_color(colors.text_strong)
                            .child(self.input),
                    )
                    .child(
                        ButtonRow::new(
                            inside,
                            [],
                            [
                                button("cancel-comment", "Cancel", self.on_cancel)
                                    .when_some(cancel, Button::shortcut),
                                button("add-comment", "Add comment", self.on_add)
                                    .style(ButtonStyle::Outline)
                                    .when_some(add, Button::shortcut),
                            ],
                        )
                        .note("Drag over the code to pick other lines"),
                    ),
            )
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
