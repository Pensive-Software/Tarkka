//! Where a reply is written, under what it answers, which says who sees it once it's added.

use gpui::{AnyElement, App, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, Typeset, dp};

use crate::{Button, ButtonRow, ButtonStyle, Callback, callback, text_area::text_area};

const BETWEEN: Dp = dp(8.);

#[derive(IntoElement)]
pub struct ReplyBox {
    input: AnyElement,
    width: Pixels,
    focused: bool,
    waits: bool,
    keys: [Option<SharedString>; 2],
    on_cancel: Option<Callback<()>>,
    on_add: Option<Callback<()>>,
}

impl ReplyBox {
    /// How many rows `input` should show.
    pub const ROWS: usize = 2;

    /// `input` takes the text.
    pub fn new(input: impl IntoElement) -> Self {
        Self {
            input: input.into_any_element(),
            width: Pixels::ZERO,
            focused: false,
            waits: false,
            keys: [None, None],
            on_cancel: None,
            on_add: None,
        }
    }

    /// How much room it has. A [`crate::CommentCard`] sets this for the one in it.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Whether it goes out with a review, instead of at once.
    pub fn waits(mut self, waits: bool) -> Self {
        self.waits = waits;
        self
    }

    /// The keys that cancel and that add the reply.
    pub fn keys(mut self, cancel: Option<SharedString>, add: Option<SharedString>) -> Self {
        self.keys = [cancel, add];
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

impl RenderOnce for ReplyBox {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (note, add) = match self.waits {
            true => ("Goes out with your review", "Add reply"),
            false => ("Everyone sees it right away", "Reply now"),
        };
        let button = |id, label, handler: Option<Callback<()>>, keys| {
            Button::new(id, label)
                .when_some(keys, Button::shortcut)
                .when_some(handler, |button, handler| {
                    button.on_click(move |window, cx| handler((), window, cx))
                })
        };
        let [cancel_keys, add_keys] = self.keys;
        let buttons = [
            button("cancel-reply", "Cancel", self.on_cancel, cancel_keys),
            button("add-reply", add, self.on_add, add_keys).style(ButtonStyle::Outline),
        ];
        div()
            .debug_selector(|| "reply-box".into())
            .flex()
            .flex_col()
            .gap(BETWEEN)
            .w(self.width)
            .typeset(cx.density().body)
            .whitespace_nowrap()
            // A click in it is for writing, not for the thread it's in.
            .occlude()
            .child(text_area(self.input, self.focused, cx))
            .child(ButtonRow::new(self.width, [], buttons).note(note))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
