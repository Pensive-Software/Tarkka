//! Buttons on one line, some at each end, that make do with the room there is: the note beside
//! them goes first, then their shortcuts, and then they wrap.

use gpui::{App, AvailableSpace, Div, Pixels, SharedString, Window, div, prelude::*, size};
use theme::ActiveTheme;

use crate::Button;

#[derive(IntoElement)]
pub struct ButtonRow {
    width: Pixels,
    note: Option<SharedString>,
    start: Vec<Button>,
    end: Vec<Button>,
}

/// How much of itself a row shows.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    All,
    Shortcuts,
    Labels,
}

impl ButtonRow {
    /// `start` at the left and `end` at the right, with `width` to share.
    pub fn new(
        width: Pixels,
        start: impl IntoIterator<Item = Button>,
        end: impl IntoIterator<Item = Button>,
    ) -> Self {
        Self {
            width,
            note: None,
            start: start.into_iter().collect(),
            end: end.into_iter().collect(),
        }
    }

    /// Something worth knowing, at the left where there's room for all of it.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    fn row(&self, shows: Shows, cx: &App) -> Div {
        let buttons = |buttons: &[Button]| {
            let buttons = buttons.iter().cloned();
            let buttons = buttons.map(|button| match shows {
                Shows::Labels => button.without_shortcut(),
                _ => button,
            });
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(buttons.collect::<Vec<_>>())
        };
        let note = self.note.clone().filter(|_| shows == Shows::All);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .whitespace_nowrap()
            .children(note.map(|note| div().text_color(cx.theme().colors.text_muted).child(note)))
            .when(!self.start.is_empty(), |row| {
                row.child(buttons(&self.start))
            })
            .child(buttons(&self.end).ml_auto().justify_end())
    }
}

impl RenderOnce for ButtonRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_one_line = size(AvailableSpace::MaxContent, AvailableSpace::MinContent);
        let shows = [Shows::All, Shows::Shortcuts].into_iter().find(|shows| {
            let mut row = self.row(*shows, cx).into_any_element();
            row.layout_as_root(on_one_line, window, cx).width <= self.width
        });
        self.row(shows.unwrap_or(Shows::Labels), cx).w(self.width)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
