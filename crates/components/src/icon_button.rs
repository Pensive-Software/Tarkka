//! A square button that shows only an icon, or a spinner while its work runs.

use gpui::{App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, dp};

use crate::{
    Callback, DrawnApart as _, Icon, IconName, OnClick as _, Spinner, Tone, callback, outcome,
    tooltip::tooltip_with_keys,
};

#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: IconName,
    size: Dp,
    color: ColorRole,
    hover_fill: ColorRole,
    tooltip: Option<SharedString>,
    keys: Option<SharedString>,
    on: bool,
    busy: bool,
    outcome: Tone,
    on_click: Option<Callback<()>>,
}

impl IconButton {
    /// A 24 px button with a 14 px icon in `text_muted`.
    pub fn new(id: impl Into<ElementId>, icon: IconName) -> Self {
        Self {
            id: id.into(),
            icon,
            size: dp(24.),
            color: |colors| colors.text_muted,
            hover_fill: |colors| colors.surface_hover,
            tooltip: None,
            keys: None,
            on: false,
            busy: false,
            outcome: Tone::Neutral,
            on_click: None,
        }
    }

    /// The button's side. The icon stays 14 px.
    pub fn size(mut self, size: Dp) -> Self {
        self.size = size;
        self
    }

    /// Picks the icon's color role.
    pub fn color(mut self, color: ColorRole) -> Self {
        self.color = color;
        self
    }

    /// For a button on a raised surface, where the usual hover fill wouldn't show.
    pub fn on_raised(mut self) -> Self {
        self.hover_fill = |colors| colors.surface_selected;
        self
    }

    /// For a button on a row that's filled with `surface_selected` by the time the pointer
    /// reaches it.
    pub fn on_selected(mut self) -> Self {
        self.hover_fill = |colors| colors.border;
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// The keys that press it, beside the tooltip's text.
    pub fn keys(mut self, keys: Option<SharedString>) -> Self {
        self.keys = keys;
        self
    }

    /// Filled, for one that turns something on and off, while that's on.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    /// Running what it started: a spinner in place of its icon, and clicks ignored.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// How its last use went, shown on it for a moment: an outline in the tone's hue, and a
    /// success or failure's mark in place of its icon.
    pub fn outcome(mut self, outcome: Tone) -> Self {
        self.outcome = outcome;
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(callback(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mark = outcome::mark(self.outcome, IconSize::Medium, cx);
        let hover = (self.hover_fill)(&cx.theme().colors);
        let filled = self.on.then_some(cx.theme().colors.surface_selected);
        let color = match self.on {
            true => cx.theme().colors.text_strong,
            false => (self.color)(&cx.theme().colors),
        };
        let radius = cx.density().radius_md;
        let ring = outcome::ring(&self.id, radius, self.outcome, window, cx);
        div()
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(self.size)
            .rounded(radius)
            .when_some(filled, |button, fill| button.bg(fill))
            .hover(move |button| button.bg(filled.unwrap_or(hover)))
            .map(|button| {
                if self.busy {
                    button.child(Spinner::new("busy").size(IconSize::Medium).color(color))
                } else if let Some(mark) = mark {
                    button.child(match &self.tooltip {
                        Some(text) => mark.marks(text.clone(), self.outcome),
                        None => mark,
                    })
                } else {
                    button.child(Icon::new(self.icon).size(IconSize::Medium).color(color))
                }
            })
            .when_some(self.tooltip, |button, text| {
                button
                    .debug_selector(|| format!("icon-button:{text}"))
                    .with_tooltip(tooltip_with_keys(text, self.keys))
            })
            .child(ring)
            .when(!self.busy, |button| button.on_click_callback(self.on_click))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
