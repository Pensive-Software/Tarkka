//! The narrow column before a line's number that says who last changed the line and how long ago.

use gpui::{App, Div, ElementId, FontWeight, SharedString, Window, div, prelude::*};
use strum::{IntoStaticStr, VariantArray};
use theme::{ActiveTheme, ColorRole, Dp, Typeset, dp};

use crate::{Avatar, Callback};

const STRIP: Dp = dp(3.);

/// How long ago a line changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray, IntoStaticStr)]
pub enum Recency {
    Day,
    Week,
    Month,
    Year,
    Older,
}

impl Recency {
    /// Drawn over `control_outline`, which is all an older line has.
    fn color(self) -> Option<ColorRole> {
        match self {
            Recency::Day => Some(|colors| colors.diff_modified),
            Recency::Week => Some(|colors| colors.age_week),
            Recency::Month => Some(|colors| colors.age_month),
            Recency::Year => Some(|colors| colors.age_year),
            Recency::Older => None,
        }
    }
}

/// Who changed a line, and when.
#[derive(Clone, Debug)]
pub struct Changed {
    pub by: SharedString,
    /// Whose picture shows, or a pattern made from the name without one.
    pub login: Option<SharedString>,
    /// Such as `3d`.
    pub age: SharedString,
    pub recency: Recency,
}

/// One line's part of the column. The lines next to each other that one commit changed are a run:
/// it has one strip in the color of its age, and the picture and age on its first line.
#[derive(Clone, Default, IntoElement)]
pub struct BlameMark {
    changed: Option<Changed>,
    starts: bool,
    ends: bool,
    pub(crate) banded: bool,
    on_hover: Option<(ElementId, Callback<bool>)>,
}

impl BlameMark {
    pub const WIDTH: Dp = dp(60.);

    /// Without `changed` it's blank, for a line that no commit has.
    pub fn new(changed: Option<Changed>) -> Self {
        Self {
            changed,
            ..Self::default()
        }
    }

    /// Whether the line is its run's first, and whether it's the last.
    pub fn edges(mut self, starts: bool, ends: bool) -> Self {
        self.starts = starts;
        self.ends = ends;
        self
    }

    /// Fills it and the number beside it, for every other run.
    pub fn banded(mut self, banded: bool) -> Self {
        self.banded = banded;
        self
    }

    /// Called with whether the pointer is on it, once it goes on or off.
    pub fn on_hover(mut self, id: impl Into<ElementId>, handler: Callback<bool>) -> Self {
        self.on_hover = Some((id.into(), handler));
        self
    }

    fn strip(&self, recency: Recency, cx: &App) -> Div {
        let colors = &cx.theme().colors;
        let rounded = |strip: Div| {
            strip
                .when(self.starts, |strip| strip.rounded_t(dp(2.)))
                .when(self.ends, |strip| strip.rounded_b(dp(2.)))
        };
        let age = (recency.color()).map(|color| rounded(div().size_full()).bg(color(colors)));
        rounded(div())
            .absolute()
            .left_0()
            .top(dp(if self.starts { 1. } else { 0. }))
            .bottom(dp(if self.ends { 1. } else { 0. }))
            .w(STRIP)
            .bg(colors.control_outline)
            .children(age)
    }
}

impl RenderOnce for BlameMark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let strip = (self.changed.as_ref()).map(|changed| self.strip(changed.recency, cx));
        let first = self.changed.filter(|_| self.starts).map(|changed| {
            div()
                .debug_selector(|| format!("blame:{}", changed.by))
                .flex()
                .items_center()
                .justify_between()
                .h(density.code.height_of_lines(1, window))
                .pl(dp(10.))
                .pr(dp(3.))
                .font_family(cx.theme().fonts.ui.clone())
                .typeset(density.label)
                .font_weight(FontWeight::NORMAL)
                .text_color(colors.text_faint)
                .child(Avatar::new(changed.by).login(changed.login).small())
                .child(changed.age)
        });
        let column = div()
            .relative()
            .flex_none()
            .w(Self::WIDTH)
            .when(self.banded, |column| column.bg(colors.surface_band))
            .children(strip)
            .children(first);
        match self.on_hover {
            Some((id, handler)) => column
                .id(id)
                .on_hover(move |hovered, window, cx| handler(*hovered, window, cx))
                .into_any_element(),
            None => column.into_any_element(),
        }
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
