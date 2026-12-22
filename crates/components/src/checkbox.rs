//! A box that's ticked, clear, or partly ticked when it stands for several that differ.

use gpui::{App, ElementId, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, IconSize, dp};

use crate::{Callback, Icon, IconName, OnClick as _, callback};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ticked {
    All,
    Some,
    None,
}

impl From<bool> for Ticked {
    fn from(on: bool) -> Self {
        if on { Self::All } else { Self::None }
    }
}

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    ticked: Ticked,
    on_click: Option<Callback<()>>,
}

impl Checkbox {
    pub const SIZE: Dp = dp(16.);

    pub fn new(id: impl Into<ElementId>, ticked: impl Into<Ticked>) -> Self {
        Self {
            id: id.into(),
            ticked: ticked.into(),
            on_click: None,
        }
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let mark = match self.ticked {
            Ticked::All => Some(IconName::Check),
            Ticked::Some => Some(IconName::Minus),
            Ticked::None => None,
        };
        let id = self.id.clone();
        let ticked = self.ticked;
        div()
            .id(self.id)
            .debug_selector(move || format!("checkbox:{id}:{ticked:?}"))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(Self::SIZE)
            .rounded(cx.density().radius_sm)
            .border_1()
            .map(|tick| match mark {
                Some(mark) => tick
                    .border_color(colors.accent_solid)
                    .bg(colors.accent_solid)
                    .child(
                        Icon::new(mark)
                            .size(IconSize::Small)
                            .color(colors.accent_label),
                    ),
                None => tick
                    .border_color(colors.text_faint)
                    .hover(|tick| tick.border_color(colors.text)),
            })
            .on_click_callback(self.on_click)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("checkbox", "gallery", || {
            let states = [
                ("Ticked", Ticked::All),
                ("Clear", Ticked::None),
                ("Some of several", Ticked::Some),
            ];
            crate::Gallery::new("Checkbox")
                .section(
                    "States",
                    states.map(|(label, ticked)| {
                        (label, Checkbox::new(label, ticked).into_any_element())
                    }),
                )
                .into_any_element()
        })
        .size(480., 160.),
    ]
}
