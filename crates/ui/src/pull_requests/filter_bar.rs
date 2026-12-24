//! The bar over the list: a field to search in, then a menu for each thing to filter by.

use components::{
    Avatar, FilterChoice, FilterMenu, Icon, IconName, MENU_CONTEXT, Opened, RangeSlider,
    ReviewMark, StatusMark, label_color,
};
use gpui::{AnyElement, App, Context, Div, Focusable, Window, actions, div, prelude::*};
use model::PullRequest;
use strum::VariantArray;
use theme::{ActiveTheme, IconSize, Typeset, dp, program_color};

use super::{
    filter::{By, Filter, Reviewed, Size, State, Value, sizes},
    page::{CONTEXT, Menu, Page},
};
use crate::{
    key_binding,
    popover::{self, PopoverHost},
    search_field::search_field,
    view_callback, view_callback_with,
};

/// How many choices a menu lists. Finding narrows a longer list down to them.
const LISTED: usize = 10;

actions!(pull_requests, [PickFound]);

pub(crate) fn bind_keys(cx: &mut App) {
    let menu = format!("{CONTEXT} > {MENU_CONTEXT}");
    cx.bind_keys([key_binding("enter", PickFound, Some(&menu), cx)]);
}

/// Whether `by` has more choices for `open` than its menu lists, so it has a field to find in.
fn has_long_list(by: By, open: &[PullRequest]) -> bool {
    Value::choices(by, open).len() > LISTED
}

impl Page {
    pub(super) fn filter_bar(&self, window: &Window, cx: &Context<Self>) -> Div {
        let finder = self.finder.read(cx);
        let search = search_field(&self.search, None, window, cx)
            .w(dp(220.))
            .max_w_full()
            .mr_2();
        let filter = finder.filter().cloned().unwrap_or_default();
        let open = finder.open();
        // A repository without labels has nothing to filter by under Label. Until the list is
        // read nobody knows, so they all show. One that's set shows too, to clear it.
        let useful = |by| match by {
            _ if finder.pulls().is_none() || filter.value(by).is_some() => true,
            By::Label => open.iter().any(|pull| !pull.labels.is_empty()),
            By::Folder => open.iter().any(|pull| !pull.folders.is_empty()),
            By::Base => Value::choices(by, open).len() > 1,
            _ => true,
        };
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_x_0p5()
            .gap_y_1p5()
            .py_4()
            .child(search)
            .children(
                (By::VARIANTS.iter().copied())
                    .filter(|&by| useful(by))
                    .map(|by| self.filter_menu(by, &filter, window, cx)),
            )
    }

    fn filter_menu(
        &self,
        by: By,
        filter: &Filter,
        window: &Window,
        cx: &Context<Self>,
    ) -> FilterMenu {
        let opened = self.menu.opened(&Menu::Filter(by));
        // A size changes as it's dragged. Saying it on the button too would move the menu that
        // hangs from it out from under the pointer.
        let value = (filter.value(by)).filter(|_| by != By::Size || opened.is_none());
        let menu = FilterMenu::new(by.name(), by.name())
            .value(value.map(Value::label))
            .on_open(view_callback(cx, move |page: &mut Self, window, cx| {
                page.open_filter(by, window, cx)
            }))
            .on_clear(view_callback(cx, move |page: &mut Self, _, cx| {
                page.narrow(|filter| filter.clear(by), cx)
            }));
        match opened {
            Some(opened) => self.open_menu(menu, opened, by, filter, window, cx),
            None => menu,
        }
    }

    fn open_menu(
        &self,
        menu: FilterMenu,
        mut opened: Opened,
        by: By,
        filter: &Filter,
        window: &Window,
        cx: &Context<Self>,
    ) -> FilterMenu {
        let open = self.finder.read(cx).open();
        let chosen = filter.value(by).cloned();
        let long = has_long_list(by, open);
        let values = self.listed_choices(by, filter, open, cx);
        if self.found_choice(cx).is_some() {
            opened.highlighted = Some(0);
        }
        let choices = values.iter().map(|value| FilterChoice {
            label: value.label(),
            mark: choice_mark(value, open, cx),
            chosen: Some(value) == chosen.as_ref(),
        });
        let below = (by == By::Size).then(|| self.custom_size(filter.size(), open, cx));
        menu.opened(opened, choices.collect())
            .find(long.then(|| search_field(&self.find, None, window, cx)))
            .below(below)
            .on_pick(view_callback_with(
                cx,
                move |page: &mut Self, index: usize, _, cx| {
                    let value = values[index].clone();
                    let set = Some(&value) == chosen.as_ref();
                    page.narrow(
                        |filter| match set {
                            true => filter.clear(by),
                            false => filter.set(value),
                        },
                        cx,
                    )
                },
            ))
            .on_close(popover::dismiss::<Menu, _>(cx))
    }

    /// The choices the menu under `by` has room for, out of those that hold what's typed in it.
    fn listed_choices(
        &self,
        by: By,
        filter: &Filter,
        open: &[PullRequest],
        cx: &App,
    ) -> Vec<Value> {
        let mut values = Value::choices(by, open);
        if has_long_list(by, open) {
            let words = self.find.read(cx).text().to_lowercase();
            values.retain(|value| value.label().to_lowercase().contains(&words));
            // The one it's set to is always in reach to unset.
            values.sort_by_key(|value| Some(value) != filter.value(by));
            values.truncate(LISTED);
        }
        values
    }

    /// The choice Enter picks: the first that holds what's typed in the open menu.
    fn found_choice(&self, cx: &App) -> Option<Value> {
        let Some(&Menu::Filter(by)) = self.menu.key() else {
            return None;
        };
        let finder = self.finder.read(cx);
        let typed = !self.find.read(cx).text().is_empty();
        let found = self.listed_choices(by, finder.filter()?, finder.open(), cx);
        found.into_iter().next().filter(|_| typed)
    }

    pub(super) fn pick_found(
        &mut self,
        _: &PickFound,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(value) = self.found_choice(cx) {
            self.narrow(|filter| filter.set(value), cx);
            self.close_popover(window, cx);
        }
    }

    /// Opens the menu under `by`, ready to type in when it has a long list to find in.
    pub(super) fn open_filter(&mut self, by: By, window: &mut Window, cx: &mut Context<Self>) {
        self.find.update(cx, |find, cx| find.set_text("", cx));
        self.open_popover(Menu::Filter(by), window, cx);
        if has_long_list(by, self.finder.read(cx).open()) {
            window.focus(&self.find.focus_handle(cx), cx);
        }
    }

    /// The range of sizes shown, over how many pull requests there are of each.
    fn custom_size(&self, size: Option<Size>, open: &[PullRequest], cx: &Context<Self>) -> Div {
        let colors = &cx.theme().colors;
        let shown = size.unwrap_or(Size::ANY);
        let slider = RangeSlider::new("size", sizes(open), (shown.from, shown.to)).on_change(
            view_callback_with(cx, |page: &mut Self, (from, to), _, cx| {
                let size = Size { from, to };
                page.narrow(
                    |filter| match size == Size::ANY {
                        true => filter.clear(By::Size),
                        false => filter.set(Value::Size(size)),
                    },
                    cx,
                )
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .w(dp(210.))
            .px_2p5()
            .pt_1()
            .pb_2()
            .typeset(cx.density().small)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_color(colors.text_muted)
                    .child("Custom")
                    .children(
                        size.map(|size| div().text_color(colors.text_strong).child(size.range())),
                    ),
            )
            .child(slider)
    }
}

/// What `value` looks like in the list, so its choice can be told by it.
fn choice_mark(value: &Value, open: &[PullRequest], cx: &App) -> Option<AnyElement> {
    let colors = &cx.theme().colors;
    let icon = |name, color| {
        Icon::new(name)
            .size(IconSize::Medium)
            .color(color)
            .into_any_element()
    };
    let mark = match value {
        Value::State(State::Ready) => icon(IconName::CircleCheck, colors.diff_added),
        Value::State(State::Draft) => icon(IconName::GitPullRequestDraft, colors.text_muted),
        Value::State(State::Conflicts) => icon(IconName::TriangleAlert, colors.diff_modified),
        Value::State(State::ChecksFailed) => icon(IconName::CircleX, colors.diff_removed),
        Value::Review(Reviewed::NotYet) => icon(IconName::Eye, colors.text_muted),
        Value::Review(Reviewed::Approved) => ReviewMark::Approved.icon(colors).into_any_element(),
        Value::Review(Reviewed::ChangesRequested) => {
            ReviewMark::ChangesRequested.icon(colors).into_any_element()
        }
        Value::Review(Reviewed::NewSince) => {
            StatusMark::Dot(|colors| colors.accent_fg).into_any_element()
        }
        Value::Author(name) => Avatar::new(name.clone()).small().into_any_element(),
        Value::Label(name) => {
            let mut labels = open.iter().flat_map(|pull| &pull.labels);
            let [red, green, blue] = labels.find(|label| label.name == *name)?.color;
            div()
                .size(dp(9.))
                .rounded_full()
                .bg(label_color(program_color(red, green, blue), cx))
                .into_any_element()
        }
        Value::Folder(_) | Value::Base(_) | Value::Size(_) => return None,
    };
    Some(mark)
}
