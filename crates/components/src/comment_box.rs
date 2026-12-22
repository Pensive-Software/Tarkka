//! Where a comment on some lines is written, under the last of them, with buttons that take in
//! more of the lines around.

use gpui::{AnyElement, App, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Density, Dp, Typeset, dp};

use crate::{
    Button, ButtonStyle, Callback, DiffRow, callback,
    comment_card::{RIGHT, WIDEST},
};

const ABOVE: Dp = dp(4.);
const BELOW: Dp = dp(8.);
const PADDING: Dp = dp(10.);
const BETWEEN: Dp = dp(8.);
const BUTTONS: Dp = dp(28.);
/// Around the text in its field.
const FIELD: Dp = dp(7.);
const BORDER: Dp = dp(1.);

#[derive(IntoElement)]
pub struct CommentBox {
    lines: SharedString,
    input: AnyElement,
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

    /// `lines` says which lines it's on, such as "Line 12", and `input` takes the text.
    pub fn new(lines: impl Into<SharedString>, input: impl IntoElement) -> Self {
        Self {
            lines: lines.into(),
            input: input.into_any_element(),
            focused: false,
            keys: [None, None],
            on_above: None,
            on_below: None,
            on_cancel: None,
            on_add: None,
        }
    }

    /// How tall it is with the space around it.
    pub fn height(density: &Density) -> Dp {
        let field = density.body.line_height * Self::ROWS as f32 + (FIELD + BORDER) * 2.;
        ABOVE + BELOW + (PADDING + BORDER) * 2. + (BUTTONS + BETWEEN) * 2. + field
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
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let button = |id: &'static str, label: &'static str, handler: Option<Callback<()>>| {
            Button::new(id, label).when_some(handler, |button, handler| {
                button.on_click(move |window, cx| handler((), window, cx))
            })
        };
        let [cancel, add] = self.keys;
        let row = || div().flex().items_center().gap_2().h(BUTTONS);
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
                        row()
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(colors.text_strong)
                                    .child(self.lines),
                            )
                            .child(button("line-above", "Add line above", self.on_above))
                            .child(button("line-below", "Add line below", self.on_below)),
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
                        row()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_color(colors.text_muted)
                                    .child("Drag over the code to pick other lines"),
                            )
                            .child(
                                button("cancel-comment", "Cancel", self.on_cancel)
                                    .when_some(cancel, Button::shortcut),
                            )
                            .child(
                                button("add-comment", "Add comment", self.on_add)
                                    .style(ButtonStyle::Outline)
                                    .when_some(add, Button::shortcut),
                            ),
                    ),
            )
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("comment_box", "gallery", || {
            let sample =
                |text: &'static str| div().h(dp(22.) * CommentBox::ROWS as f32).child(text);
            crate::Gallery::new("CommentBox")
                .section(
                    "Writing",
                    [(
                        "On several lines",
                        CommentBox::new("3 lines, 53-55", sample("Could this be a data class?"))
                            .focused(true)
                            .keys(Some("Esc".into()), Some("Ctrl Enter".into()))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(900., 300.),
    ]
}
