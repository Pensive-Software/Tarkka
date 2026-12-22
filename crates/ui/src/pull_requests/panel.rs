//! The panel beside the rail: All open, For you, the person's own filters and the suggested ones,
//! each with how many it finds.

use components::{Icon, IconName, ListRow};
use gpui::{AnyElement, Context, Div, ElementId, Entity, FontWeight, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, IconSize, Typeset, dp};

use super::{
    filter::Filter,
    finder::{Entry, Finder, Kind, Place},
};
use crate::view_callback_with;

pub(crate) struct FiltersPanel {
    finder: Entity<Finder>,
}

impl FiltersPanel {
    pub fn new(finder: Entity<Finder>, cx: &mut Context<Self>) -> Self {
        cx.observe(&finder, |_, _, cx| cx.notify()).detach();
        Self { finder }
    }

    fn row(
        &self,
        place: Place,
        count: Option<(usize, ColorRole)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let finder = self.finder.read(cx);
        let colors = &cx.theme().colors;
        let (name, look) = finder.title(place);
        let id: ElementId = match place {
            Place::All => "all".into(),
            Place::ForYou => "for-you".into(),
            Place::Filter(id) => ("filter", id).into(),
        };
        let row = ListRow::new(id, name)
            .large()
            .leading(look.icon(colors).size(IconSize::Large))
            .selected(finder.place() == place)
            .on_click(view_callback_with(cx, move |panel: &mut Self, _, _, cx| {
                panel.finder.update(cx, |finder, cx| finder.show(place, cx))
            }));
        // Nothing is counted until the list is read.
        match count.filter(|_| finder.pulls().is_some()) {
            Some((count, color)) => row.trailing(
                div()
                    .typeset(cx.density().body)
                    .text_color(color(colors))
                    .child(count.to_string()),
            ),
            None => row,
        }
        .into_any_element()
    }

    fn entry(&self, entry: &Entry, cx: &Context<Self>) -> AnyElement {
        let count = self.finder.read(cx).count(entry.saved());
        self.row(
            Place::Filter(entry.id),
            Some((count, |colors| colors.text_faint)),
            cx,
        )
    }

    fn new_filter(&self, cx: &Context<Self>) -> ListRow {
        let making = self.finder.read(cx).entries(Kind::New).next().is_some();
        let plus = Icon::new(IconName::Plus)
            .size(IconSize::Large)
            .color(cx.theme().colors.text_muted);
        ListRow::new("new-filter", "New filter")
            .large()
            .leading(plus)
            .muted()
            .selected(making)
            .on_click(view_callback_with(cx, |panel: &mut Self, _, _, cx| {
                panel.finder.update(cx, |finder, cx| finder.start_new(cx))
            }))
    }
}

impl Render for FiltersPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let finder = self.finder.read(cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let section = || -> Div {
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap_0p5()
                .px_2()
                .py_3()
                .border_b_1()
                .border_color(colors.border_subtle)
        };
        let heading = |name: &'static str| {
            div()
                .flex()
                .items_center()
                .h(density.row_height)
                .px_2()
                .typeset(density.body)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.text_strong)
                .child(name)
        };
        let entries = |kind| -> Vec<_> {
            (finder.entries(kind).map(|entry| self.entry(entry, cx))).collect()
        };
        let everything = finder.count(&Filter::default());
        let wanted = finder.pulls().map_or(0, |pulls| pulls.wanted.len());
        let suggested = entries(Kind::Suggested);
        div()
            .id("pull-requests-panel")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .border_r_1()
            .border_color(colors.border_subtle)
            .bg(colors.surface_panel)
            .child(section().child(self.row(
                Place::All,
                Some((everything, |colors| colors.text_faint)),
                cx,
            )))
            .child(section().child(self.row(
                Place::ForYou,
                (wanted > 0).then_some((wanted, |colors| colors.diff_modified)),
                cx,
            )))
            .child(
                section()
                    .when(suggested.is_empty(), |section| section.border_b(dp(0.)))
                    .child(heading("Your filters"))
                    .children(entries(Kind::Own))
                    .child(self.new_filter(cx)),
            )
            .when(!suggested.is_empty(), |panel| {
                panel.child(
                    section()
                        .border_b(dp(0.))
                        .child(heading("Suggested"))
                        .children(suggested),
                )
            })
    }
}
