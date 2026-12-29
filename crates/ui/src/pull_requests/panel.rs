//! The panel beside the rail, which lists the filters with how many each finds.

use components::{Icon, IconName, ListRow};
use gpui::{AnyElement, Context, Div, ElementId, Entity, FontWeight, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::finder::{Entry, Finder, Kind, Place};
use crate::view_callback_with;

pub(crate) struct FiltersPanel {
    finder: Entity<Finder>,
}

impl FiltersPanel {
    pub fn new(finder: Entity<Finder>, cx: &mut Context<Self>) -> Self {
        cx.observe(&finder, |_, _, cx| cx.notify()).detach();
        Self { finder }
    }

    /// Marks a `count` that can still grow while the list is read.
    fn row(&self, place: Place, count: Option<usize>, cx: &Context<Self>) -> AnyElement {
        let finder = self.finder.read(cx);
        let colors = &cx.theme().colors;
        let (name, look) = finder.title(place);
        let id: ElementId = match place {
            Place::All => "all".into(),
            Place::ForYou => "for-you".into(),
            Place::Filter(id) => ("filter", id).into(),
        };
        let selected = finder.place() == place;
        let row = ListRow::new(id, name)
            .large()
            .leading(look.icon(colors).size(IconSize::Large))
            .selected(selected)
            .on_click(view_callback_with(cx, move |panel: &mut Self, _, _, cx| {
                panel.finder.update(cx, |finder, cx| finder.show(place, cx))
            }));
        // Nothing is counted until the list is read.
        match count.filter(|_| finder.pulls(cx).is_some()) {
            Some(count) => row.trailing(
                div()
                    .typeset(cx.density().body)
                    .text_color(match place {
                        Place::ForYou => colors.diff_modified,
                        _ => colors.faint_text(selected),
                    })
                    .child(
                        match place == Place::All || finder.list().read(cx).is_whole() {
                            true => count.to_string(),
                            false => format!("{count}+"),
                        },
                    ),
            ),
            None => row,
        }
        .into_any_element()
    }

    fn entry(&self, entry: &Entry, cx: &Context<Self>) -> AnyElement {
        let count = self.finder.read(cx).count(entry.saved(), cx);
        self.row(Place::Filter(entry.id), Some(count), cx)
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
        let own = finder.entries(Kind::Own).map(|entry| self.entry(entry, cx));
        let list = finder.list().read(cx);
        let everything = match list.is_whole() {
            true => finder.open(cx).len(),
            false => list.total(),
        };
        let wanted = finder.pulls(cx).map_or(0, |pulls| pulls.wanted().count());
        let suggested = (finder.entries(Kind::Suggested)).map(|entry| self.entry(entry, cx));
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
            .child(section().child(self.row(Place::All, Some(everything), cx)))
            .child(section().child(self.row(Place::ForYou, (wanted > 0).then_some(wanted), cx)))
            .child(
                section()
                    .child(heading("Your filters"))
                    .children(own)
                    .child(self.new_filter(cx)),
            )
            .child(
                section()
                    .border_b(dp(0.))
                    .child(heading("Suggested"))
                    .children(suggested),
            )
    }
}
