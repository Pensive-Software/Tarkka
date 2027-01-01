//! A small raised box for what doesn't fit where it's anchored, or for how an action there went.

use gpui::{AnyElement, AnyView, App, Context, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, HAIRLINE, IconSize, Shadow, Typeset, dp};

use crate::{Kbd, Tag, Tone, error_text::ErrorText};

#[derive(IntoElement)]
pub struct Tooltip {
    content: AnyElement,
    tone: Tone,
    tag: Option<Tag>,
    detail: Option<AnyElement>,
    shortcut: Option<(SharedString, SharedString)>,
}

impl Tooltip {
    pub fn new(content: impl IntoElement) -> Self {
        Self {
            content: content.into_any_element(),
            tone: Tone::Neutral,
            tag: None,
            detail: None,
            shortcut: None,
        }
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// Follows the content on its line, such as where a failure came from.
    pub fn tag(mut self, tag: Tag) -> Self {
        self.tag = Some(tag);
        self
    }

    /// A second line in the code font, such as the error's message. It wraps where the first line
    /// never does.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(ErrorText(detail.into()).into_any_element());
        self
    }

    /// A second line in the interface's font, which wraps like [`Self::detail`].
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.detail = Some(note.into().into_any_element());
        self
    }

    /// An action the tooltip offers while it's open, such as `Copy` on `Ctrl Shift C`.
    pub fn shortcut(
        mut self,
        label: impl Into<SharedString>,
        keys: impl Into<SharedString>,
    ) -> Self {
        self.shortcut = Some((label.into(), keys.into()));
        self
    }
}

impl RenderOnce for Tooltip {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        div()
            .flex()
            .items_center()
            .gap_2p5()
            .py_1()
            .pl_2()
            .pr_1p5()
            .rounded(density.radius_md)
            .border_1()
            .border_color(self.tone.outline(colors))
            .bg(colors.surface_raised)
            .shadow(Shadow::Small.layers(cx))
            .typeset(density.small)
            .text_color(if self.tone == Tone::Neutral {
                colors.text
            } else {
                colors.text_strong
            })
            .whitespace_nowrap()
            .when(self.detail.is_some(), |tooltip| tooltip.py_1p5().px_2p5())
            // The key cap's border makes it 2 px taller than the text, which this takes back so
            // every one-line tooltip is the same height.
            .when(self.shortcut.is_some(), |tooltip| tooltip.py(dp(3.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .children(self.tone.icon(IconSize::Medium, colors))
                            .child(self.content)
                            .children(self.tag),
                    )
                    .children(self.detail.map(|detail| {
                        div()
                            .max_w(dp(280.))
                            .whitespace_normal()
                            .text_color(colors.text_muted)
                            .child(detail)
                    })),
            )
            .when_some(self.shortcut, |tooltip, (label, keys)| {
                tooltip
                    .child(div().w(HAIRLINE).self_stretch().bg(colors.border_subtle))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_color(colors.text_faint)
                            .child(label)
                            .child(Kbd::new(keys)),
                    )
            })
    }
}

/// A tooltip of plain text for GPUI's own `tooltip`, which shows it after the pointer rests.
pub fn text_tooltip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView {
    tooltip_with_keys(text, None)
}

/// The same, with the keys that do what it says.
pub(crate) fn tooltip_with_keys(
    text: SharedString,
    keys: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| {
        let (text, keys) = (text.clone(), keys.clone());
        cx.new(|_| TextTooltip { text, keys }).into()
    }
}

struct TextTooltip {
    text: SharedString,
    keys: Option<SharedString>,
}

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = self.text.clone();
        let keys = self.keys.clone().map(Kbd::new);
        let content = div().flex().items_center().gap_2();
        let content = content.child(text.clone()).children(keys);
        // It's drawn apart from the window, so it doesn't inherit the window's font, and a browser has
        // no system font to fall back to.
        div()
            .debug_selector(|| format!("tooltip:{text}"))
            .font_family(cx.theme().fonts.ui.clone())
            .child(Tooltip::new(content))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;

#[cfg(test)]
mod tests;
