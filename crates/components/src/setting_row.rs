//! One setting in a card: its name and description, its control, and once it's changed, a button
//! before the control that goes back to the default.

use std::ops::Range;

use gpui::{
    AnyElement, App, ElementId, HighlightStyle, SharedString, StyledText, Window, div, prelude::*,
};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use crate::{
    Callback, DrawnApart as _, Icon, IconButton, IconName, Tag, callback, tooltip::text_tooltip,
};

struct Link {
    text: SharedString,
    tooltip: SharedString,
    on_click: Callback<()>,
}

#[derive(IntoElement)]
pub struct SettingRow {
    id: ElementId,
    name: SharedString,
    tag: Option<SharedString>,
    description: SharedString,
    matches: Vec<Range<usize>>,
    control: AnyElement,
    note: Option<SharedString>,
    link: Option<Link>,
    warning: Option<SharedString>,
    default: Option<SharedString>,
    on_reset: Option<Callback<()>>,
    below: Option<AnyElement>,
}

impl SettingRow {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        description: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            tag: None,
            description: description.into(),
            matches: Vec::new(),
            control: control.into_any_element(),
            note: None,
            link: None,
            warning: None,
            default: None,
            on_reset: None,
            below: None,
        }
    }

    /// Tags the name with `tag`, such as the project whose settings change the value.
    pub fn tag(mut self, tag: Option<SharedString>) -> Self {
        self.tag = tag;
        self
    }

    /// Byte ranges of the name that matched a search.
    pub fn matches(mut self, matches: Vec<Range<usize>>) -> Self {
        self.matches = matches;
        self
    }

    /// Shows `note` under the description, for something worth knowing about the value.
    pub fn note(mut self, note: Option<SharedString>) -> Self {
        self.note = note;
        self
    }

    /// Adds `text` after the note as a link, which shows `tooltip` and runs `on_click`.
    pub fn link(
        mut self,
        text: impl Into<SharedString>,
        tooltip: impl Into<SharedString>,
        on_click: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.link = Some(Link {
            text: text.into(),
            tooltip: tooltip.into(),
            on_click: callback(on_click),
        });
        self
    }

    /// Shows `warning` under the description, for a value that costs something.
    pub fn warning(mut self, warning: Option<SharedString>) -> Self {
        self.warning = warning;
        self
    }

    /// Marks the setting as changed. The reset button's tooltip names `default`.
    pub fn changed_from(mut self, default: Option<SharedString>) -> Self {
        self.default = default;
        self
    }

    pub fn on_reset(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(callback(handler));
        self
    }

    /// Shows `below` under the text and the control, for a value too large to sit beside its name,
    /// such as a list.
    pub fn below(mut self, below: Option<impl IntoElement>) -> Self {
        self.below = below.map(IntoElement::into_any_element);
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let reset = self.default.zip(self.on_reset).map(|(default, handler)| {
            IconButton::new("reset", IconName::RotateCcw)
                .size(dp(20.))
                .on_raised()
                .tooltip(format!("Reset to {default}"))
                .on_click(move |window, cx| handler((), window, cx))
        });
        let name =
            StyledText::new(self.name).with_highlights(self.matches.into_iter().map(|range| {
                (
                    range,
                    HighlightStyle {
                        color: Some(colors.accent_fg),
                        ..Default::default()
                    },
                )
            }));
        let line = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_4()
            .gap_y_2()
            .child(
                div()
                    .flex_1()
                    // With less room than this beside the control, the control goes below.
                    .min_w(dp(200.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .typeset(density.body)
                            .text_color(colors.text)
                            .child(name)
                            .children(self.tag.map(Tag::new)),
                    )
                    .child(
                        div()
                            .typeset(density.small)
                            .text_color(colors.text_faint)
                            .child(self.description),
                    )
                    .when(self.note.is_some() || self.link.is_some(), |text| {
                        text.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_x_1()
                                .mt_0p5()
                                .typeset(density.small)
                                .text_color(colors.text_muted)
                                .children(self.note)
                                .children(self.link.map(|link| {
                                    let on_click = link.on_click;
                                    div()
                                        .id("link")
                                        .min_w_0()
                                        .underline()
                                        .text_decoration_color(colors.text_faint)
                                        .cursor_pointer()
                                        .hover(|link| {
                                            link.text_color(colors.text)
                                                .text_decoration_color(colors.text_muted)
                                        })
                                        .with_tooltip(text_tooltip(link.tooltip))
                                        .on_click(move |_, window, cx| on_click((), window, cx))
                                        .child(link.text)
                                })),
                        )
                    })
                    .children(self.warning.map(|warning| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .mt_0p5()
                            .typeset(density.small)
                            .text_color(colors.diff_modified)
                            .child(
                                Icon::new(IconName::TriangleAlert)
                                    .size(IconSize::Small)
                                    .color(colors.diff_modified),
                            )
                            .child(warning)
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .children(reset)
                    .child(self.control),
            );
        div()
            .id(self.id)
            .px(density.row_padding)
            .py((density.row_height - dp(8.)) / 2.)
            .child(line)
            .children(self.below.map(|below| div().mt_2().child(below)))
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
