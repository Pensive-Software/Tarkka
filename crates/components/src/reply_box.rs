//! The box for writing a reply at the end of a thread. A note beside its buttons says whether
//! everyone sees the reply right away, or only once the person sends their review.

use gpui::{AnyElement, App, Pixels, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, Typeset, dp};

use crate::{Button, ButtonRow, ButtonStyle, Callback, callback, text_area::text_area};

const BETWEEN: Dp = dp(8.);

#[derive(IntoElement)]
pub struct ReplyBox {
    input: AnyElement,
    width: Pixels,
    focused: bool,
    joins_review: bool,
    editing: bool,
    keys: [Option<SharedString>; 2],
    on_cancel: Option<Callback<()>>,
    on_add: Option<Callback<()>>,
}

impl ReplyBox {
    /// How many lines of text fit in the box before it scrolls.
    pub const ROWS: usize = 2;

    pub fn new(input: impl IntoElement) -> Self {
        Self {
            input: input.into_any_element(),
            width: Pixels::ZERO,
            focused: false,
            joins_review: false,
            editing: false,
            keys: [None, None],
            on_cancel: None,
            on_add: None,
        }
    }

    /// How wide the box is. [`crate::CommentCard::reply_box`] sets this for a box in a card.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Whether the reply becomes part of the person's unsent review, instead of being sent right
    /// away.
    pub fn joins_review(mut self, joins_review: bool) -> Self {
        self.joins_review = joins_review;
        self
    }

    /// Whether the text is of a reply that's already in the person's unsent review.
    pub fn editing(mut self, editing: bool) -> Self {
        self.editing = editing;
        self
    }

    /// The shortcuts to show on the two buttons.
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
        let note = self.joins_review.then_some("Goes out with your review");
        let add = match (self.editing, self.joins_review) {
            (true, _) => "Save",
            (false, true) => "Add reply",
            (false, false) => "Reply now",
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
            // Clicking a thread closes it. Clicking in the box shouldn't.
            .block_mouse_except_scroll()
            .child(text_area(self.input, self.focused, cx))
            .child(ButtonRow::new(self.width, [], buttons).when_some(note, ButtonRow::note))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
