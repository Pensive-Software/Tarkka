//! The line over the list: the icon and name of what shows, how much it finds, and what can be done
//! with it.

use components::{
    Button, ButtonStyle, FadeText, Icon, IconName, IconPicker, OpensMenu as _, callback, fade_cut,
};
use gpui::{AnyElement, App, Context, Div, Focusable as _, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, IconSize, Typeset, dp};

use super::{
    finder::{Finder, Kind},
    look::{COLORS, ICONS, Look},
    page::{Menu, Page},
};
use crate::{
    age::age,
    popover::{self, PopoverHost},
    view_callback, view_callback_with,
};

/// How much of the header's right end Delete stays out of, wide enough for any save button.
const SAVE_WIDTH: Dp = dp(130.);

impl Page {
    /// The icon and name of what shows, how much it finds, and what can be done with it.
    pub(super) fn header(&self, window: &Window, cx: &Context<Self>) -> Div {
        let finder = self.finder.read(cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let (name, look) = finder.title(finder.place());
        let editable = (finder.entry()).is_some_and(|entry| entry.kind != Kind::Suggested);
        let (icon, name) = match editable {
            true => (self.icon_button(look, cx), self.name_field(window, cx)),
            false => (
                title_icon(look, cx).into_any_element(),
                FadeText::new(name, |colors| colors.surface_app).into_any_element(),
            ),
        };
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(dp(10.))
                    .max_w_full()
                    .typeset(density.heading)
                    .text_color(colors.text_strong)
                    .child(icon)
                    .child(name),
            )
            .children(count.map(|count| {
                div()
                    .flex_none()
                    .typeset(density.body)
                    .text_color(colors.text_muted)
                    .child(count)
            }))
            .children(self.delete(cx))
            .children(self.stale(cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .max_w_full()
                    .ml_auto()
                    .children(self.actions(cx)),
            )
    }

    /// The filter's icon, on a button that opens the ones to pick from.
    fn icon_button(&self, look: Look, cx: &Context<Self>) -> AnyElement {
        let colors = &cx.theme().colors;
        let opened = self.menu.opened(&Menu::Icon);
        let picker = opened.as_ref().map(|opened| {
            let icon = ICONS.iter().position(|&icon| icon == look.icon);
            IconPicker::new(ICONS, COLORS, icon, look.color)
                .focus(opened.focus.clone())
                .on_icon(view_callback_with(
                    cx,
                    |page: &mut Self, icon: usize, _, cx| {
                        (page.finder).update(cx, |finder, cx| finder.set_icon(ICONS[icon], cx))
                    },
                ))
                .on_color(view_callback_with(cx, |page: &mut Self, color, _, cx| {
                    (page.finder).update(cx, |finder, cx| finder.set_color(color, cx))
                }))
                .on_close(popover::dismiss::<Menu, _>(cx))
        });
        div()
            .id("filter-icon")
            .debug_selector(|| "filter-icon".into())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(dp(28.))
            .rounded(cx.density().radius_md)
            .border_1()
            .border_color(colors.border)
            .opens_menu(
                picker.is_some(),
                |colors| colors.surface_hover,
                Some(callback(view_callback(
                    cx,
                    |page: &mut Self, window, cx| page.open_popover(Menu::Icon, window, cx),
                ))),
                cx,
            )
            .child(title_icon(look, cx))
            .children(picker)
            .into_any_element()
    }

    /// The name of one of the person's own filters, to type over. It's as wide as what it says.
    fn name_field(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let name = self.name.read(cx).text().clone();
        let says = match name.is_empty() {
            true => "Name this filter".into(),
            false => name,
        };
        // While it's typed in, it scrolls to keep the cursor in sight instead.
        let typing = self.name.focus_handle(cx).is_focused(window);
        let width = div()
            .relative()
            .flex_none()
            .whitespace_nowrap()
            .pr_1()
            .child(div().invisible().child(says))
            .children((!typing).then(|| fade_cut(|colors| colors.surface_app, cx)));
        div()
            .relative()
            .flex()
            .min_w_0()
            .max_w(dp(360.))
            .overflow_hidden()
            .child(div().absolute().inset_0().child(self.name.clone()))
            .child(width)
            .into_any_element()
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
                .flex_wrap()
                .items_center()
                .gap_2()
                .max_w_full()
                .pl_2()
                .typeset(cx.density().small)
                .text_color(colors.text)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .max_w_full()
                        .child(div().flex_none().child(warning))
                        .child(
                            div()
                                .min_w_0()
                                .child(format!("Can't reach GitHub, showing the list from {from}")),
                        ),
                )
                .child(
                    Button::new("try-again", "Try again")
                        .icon(IconName::RefreshCw)
                        .small(),
                ),
        )
    }

    fn act(
        label: &'static str,
        act: fn(&mut Finder, &mut Context<Finder>),
        cx: &Context<Self>,
    ) -> Button {
        Button::new(label, label).on_click(view_callback(cx, move |page: &mut Self, _, cx| {
            page.finder.update(cx, act)
        }))
    }

    /// Deletes a filter with nothing left to save. Saving one makes this show, so it stays clear of
    /// where the save button was, or a double click on that would delete what it saved.
    fn delete(&self, cx: &Context<Self>) -> Option<Div> {
        let entry = self.finder.read(cx).entry()?;
        (entry.kind == Kind::Own && !entry.changed()).then(|| {
            div()
                .flex_none()
                .mr(SAVE_WIDTH)
                // A page barely wider than the save button has nowhere clear of it.
                .capture_any_mouse_down(|event, _, cx| {
                    if event.click_count > 1 {
                        cx.stop_propagation()
                    }
                })
                .child(Self::act("Delete", Finder::remove, cx))
        })
    }

    fn actions(&self, cx: &Context<Self>) -> Vec<Button> {
        let finder = self.finder.read(cx);
        let act = |label, act| Self::act(label, act, cx);
        let save = |label| act(label, Finder::save).style(ButtonStyle::Outline);
        let set = finder.filter().is_some_and(|filter| !filter.is_empty());
        match finder.entry() {
            None if set => vec![save("Save as filter")],
            None => Vec::new(),
            Some(entry) => match entry.kind {
                Kind::Suggested => vec![act("Hide", Finder::remove), save("Keep this filter")],
                Kind::New if set => vec![act("Cancel", Finder::remove), save("Save")],
                Kind::New => vec![act("Cancel", Finder::remove)],
                Kind::Own if entry.changed() => vec![act("Undo", Finder::undo), save("Save")],
                Kind::Own => Vec::new(),
            },
        }
    }
}

/// `look`, at the size it has beside a page's title.
fn title_icon(look: Look, cx: &App) -> Icon {
    look.icon(&cx.theme().colors).size(IconSize::XLarge)
}
