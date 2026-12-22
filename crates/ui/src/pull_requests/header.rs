//! The line over the list: the icon and name of what shows, and how much it finds.

use components::{Button, Icon, IconName};
use gpui::{Context, Div, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{finder::Kind, page::Page};
use crate::age::age;

impl Page {
    pub(super) fn header(&self, cx: &Context<Self>) -> Div {
        let finder = self.finder.read(cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let (name, look) = finder.title(finder.place());
        let narrowed = match finder.entry() {
            Some(entry) if entry.kind != Kind::New => entry.changed(),
            _ => finder.filter().is_some_and(|filter| !filter.is_empty()),
        };
        let count = finder.filter().filter(|_| finder.pulls().is_some());
        let count = count.map(|_| match (self.listed.len(), narrowed) {
            (count, true) => format!("{count} match"),
            (count, false) => count.to_string(),
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .flex_wrap()
            .gap_x(dp(10.))
            .gap_y_2()
            .min_h(density.row_height)
            .mt_6()
            .child(look.icon(colors).size(IconSize::XLarge))
            .child(
                div()
                    .flex_none()
                    .typeset(density.heading)
                    .text_color(colors.text_strong)
                    .child(name),
            )
            .children(count.map(|count| {
                div()
                    .flex_none()
                    .typeset(density.body)
                    .text_color(colors.text_muted)
                    .child(count)
            }))
            .children(self.stale(cx))
    }

    /// Says the list is an old one, while GitHub can't be reached.
    fn stale(&self, cx: &Context<Self>) -> Option<Div> {
        let read = self.finder.read(cx).stale()?;
        let colors = &cx.theme().colors;
        let warning = Icon::new(IconName::TriangleAlert)
            .size(IconSize::Medium)
            .color(colors.diff_modified);
        let from = match age(self.now(cx), read) {
            // The clock was moved back since.
            age if age.is_empty() => "earlier".into(),
            age => format!("{age} ago"),
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .ml_2()
                .typeset(cx.density().small)
                .text_color(colors.text)
                .child(warning)
                .child(format!("Can't reach GitHub, showing the list from {from}"))
                .child(
                    Button::new("try-again", "Try again")
                        .icon(IconName::RefreshCw)
                        .small(),
                ),
        )
    }
}
