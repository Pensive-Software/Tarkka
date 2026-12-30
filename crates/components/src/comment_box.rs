//! Where a comment on some lines is written, under the last of them, with buttons that take in
//! more of the lines around.

use gpui::{AnyElement, App, Div, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use crate::{
    Button, ButtonRow, ButtonStyle, Callback, DiffRow, Icon, IconName, callback,
    comment_card::{RIGHT, WIDEST, width_inside},
    height_at,
    text_area::text_area,
};

const ABOVE: Dp = dp(4.);
const BELOW: Dp = dp(8.);
const PADDING: Dp = dp(10.);
const BETWEEN: Dp = dp(8.);

#[derive(IntoElement)]
pub struct CommentBox {
    lines: SharedString,
    input: AnyElement,
    width: Pixels,
    focused: bool,
    private: bool,
    editing: bool,
    to_file: Option<SharedString>,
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
            private: false,
            editing: false,
            to_file: None,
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

    /// Says that nobody else sees it yet, for where it's saved before it's sent.
    pub fn private(mut self, private: bool) -> Self {
        self.private = private;
        self
    }

    /// Whether the text is of a comment that was already added.
    pub fn editing(mut self, editing: bool) -> Self {
        self.editing = editing;
        self
    }

    /// Says why it goes on the whole file instead of on its lines, before it does.
    pub fn to_file(mut self, why: impl Into<SharedString>) -> Self {
        self.to_file = Some(why.into());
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

    /// How far under its top the field for the text starts. Only for while a view draws.
    pub fn field_top(&self, window: &mut Window, cx: &mut App) -> Pixels {
        let inside = self.inside(window);
        let head = height_at(inside, self.head(cx), window, cx);
        // The field comes after the same space as the head, less the one around the box.
        (ABOVE + PADDING + BETWEEN).to_pixels(window.rem_size()) + head
    }

    fn inside(&self, window: &Window) -> Pixels {
        width_inside(self.width, window) - (PADDING * 2.).to_pixels(window.rem_size())
    }

    /// What's over the field.
    fn head(&self, cx: &App) -> Div {
        let colors = &cx.theme().colors;
        let grow = [
            ("line-above", "Add line above", &self.on_above),
            ("line-below", "Add line below", &self.on_below),
        ];
        let grow = grow.into_iter().filter_map(|(id, label, handler)| {
            handler.as_ref()?;
            Some(button(id, label, handler.clone()))
        });
        let to_file = self.to_file.clone().map(|why| {
            div()
                .debug_selector(|| "to-file".into())
                .flex()
                .items_start()
                .gap_2()
                .typeset(cx.density().small)
                .child(
                    Icon::new(IconName::FileText)
                        .size(IconSize::Medium)
                        .color(colors.text_muted),
                )
                .child(div().flex_1().min_w_0().whitespace_normal().child(why))
        });
        div()
            .font_family(cx.theme().fonts.ui.clone())
            .typeset(cx.density().body)
            .whitespace_nowrap()
            .flex()
            .flex_col()
            .gap(BETWEEN)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_color(colors.text_strong)
                            .child(self.lines.clone()),
                    )
                    .child(div().flex().flex_wrap().gap_2().children(grow)),
            )
            .children(to_file)
    }
}

fn button(id: &'static str, label: &'static str, handler: Option<Callback<()>>) -> Button {
    Button::new(id, label).when_some(handler, |button, handler| {
        button.on_click(move |window, cx| handler((), window, cx))
    })
}

impl RenderOnce for CommentBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (inside, head) = (self.inside(window), self.head(cx));
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let [cancel, add] = self.keys;
        let label = match (&self.to_file, self.editing) {
            (Some(_), _) => "Add to the file",
            (None, true) => "Save",
            (None, false) => "Add comment",
        };
        let note = self.to_file.is_none().then_some(match self.private {
            true => "Only you see it until you send your review",
            false => "Drag over the code to pick other lines",
        });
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
                    .block_mouse_except_scroll()
                    .child(head)
                    .child(
                        text_area(self.input, self.focused, cx)
                            .debug_selector(|| "comment-field".into()),
                    )
                    .child(
                        ButtonRow::new(
                            inside,
                            [],
                            [
                                button("cancel-comment", "Cancel", self.on_cancel)
                                    .when_some(cancel, Button::shortcut),
                                button("add-comment", label, self.on_add)
                                    .style(ButtonStyle::Outline)
                                    .when_some(add, Button::shortcut),
                            ],
                        )
                        .when_some(note, ButtonRow::note),
                    ),
            )
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
