//! Buttons joined into one control, for a few related actions that sit side by side.

use gpui::{App, Window, div, prelude::*};

use crate::{Button, button::Joined};

#[derive(IntoElement)]
pub struct ButtonGroup {
    buttons: Vec<Button>,
}

impl ButtonGroup {
    pub fn new(buttons: impl IntoIterator<Item = Button>) -> Self {
        Self {
            buttons: buttons.into_iter().collect(),
        }
    }
}

impl RenderOnce for ButtonGroup {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let last = self.buttons.len().saturating_sub(1);
        div()
            .flex()
            .flex_none()
            .children(
                self.buttons
                    .into_iter()
                    .enumerate()
                    .map(|(index, mut button)| {
                        button.joined = Some(Joined {
                            first: index == 0,
                            last: index == last,
                            edge: true,
                        });
                        button
                    }),
            )
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
