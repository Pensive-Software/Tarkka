//! The page beside the panel, and the list of the pull requests it finds.

use std::{collections::HashMap, ops::Range, time::SystemTime};

use components::PanelMessage;
use gpui::{
    App, Context, Div, Entity, FocusHandle, Focusable, Pixels, ScrollEvent, SharedString,
    UniformListScrollHandle, Window, div, prelude::*, uniform_list,
};
use model::Projects;
use theme::{ActiveTheme, Dp, Typeset, dp};

use super::{
    columns::{Columns, Fit},
    filter::{By, Filter},
    finder::{Finder, Place},
    hover::Hovered,
    row::RowId,
};
use crate::{
    popover::{self, Popover, PopoverHost},
    smooth_scroll::SmoothScroll,
    text_input::{Changed, TextInput},
};

/// The page's key context.
pub(super) const CONTEXT: &str = "PullRequests";
const WIDEST: Dp = dp(1120.);

/// What the list is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sort {
    /// The one updated last first.
    Updated,
    /// The smallest first.
    Lines,
}

/// The menus the page opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Menu {
    Filter(By),
    /// The icon beside a filter's name.
    Icon,
}

/// Where a list is scrolled to, which each place keeps while it lists the same.
struct List {
    scroll: UniformListScrollHandle,
    glide: SmoothScroll,
    filter: Filter,
    sort: Sort,
}

impl Default for List {
    fn default() -> Self {
        let scroll = UniformListScrollHandle::new();
        Self {
            glide: SmoothScroll::uniform_list(&scroll),
            scroll,
            filter: Filter::default(),
            sort: Sort::Updated,
        }
    }
}

pub(crate) struct Page {
    pub(super) finder: Entity<Finder>,
    /// Read for the time, which mocks hold still.
    projects: Entity<Projects>,
    focus_handle: FocusHandle,
    pub(super) search: Entity<TextInput>,
    pub(super) name: Entity<TextInput>,
    /// Narrows the choices in the open filter's menu.
    pub(super) find: Entity<TextInput>,
    pub(super) menu: Popover<Menu>,
    pub(super) columns: Columns,
    pub(super) sort: Sort,
    pub(super) hovered: Option<Hovered>,
    pub(super) hovered_row: Option<RowId>,
    lists: HashMap<Place, List>,
    pub(super) groups_glide: SmoothScroll,
    /// The place `listed` is for.
    place: Place,
    /// The pull requests listed, by their index among the open ones.
    pub(super) listed: Vec<usize>,
}

impl Focusable for Page {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PopoverHost<Menu> for Page {
    fn popover(&mut self) -> &mut Popover<Menu> {
        &mut self.menu
    }
}

impl Page {
    pub fn new(finder: Entity<Finder>, projects: Entity<Projects>, cx: &mut Context<Self>) -> Self {
        let input = |placeholder: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut input = TextInput::new(cx);
                input.set_placeholder(placeholder, cx);
                input
            })
        };
        let search = input("Search", cx);
        let name = input("Name this filter", cx);
        let find = input("Find", cx);
        cx.observe(&finder, |page, _, cx| page.follow_finder(cx))
            .detach();
        cx.subscribe(&search, |page, search, _: &Changed, cx| {
            let text = search.read(cx).text().clone();
            page.narrow(|filter| filter.text = text, cx);
        })
        .detach();
        cx.subscribe(&name, |page, name, _: &Changed, cx| {
            let name = name.read(cx).text().clone();
            page.finder.update(cx, |finder, cx| finder.rename(name, cx));
        })
        .detach();
        cx.subscribe(&find, |_, _, _: &Changed, cx| cx.notify())
            .detach();
        let mut page = Self {
            finder,
            projects,
            focus_handle: cx.focus_handle(),
            search,
            name,
            find,
            menu: Popover::default(),
            columns: Columns::default(),
            sort: Sort::Updated,
            hovered: None,
            hovered_row: None,
            lists: HashMap::new(),
            groups_glide: SmoothScroll::new(),
            place: Place::All,
            listed: Vec::new(),
        };
        page.follow_finder(cx);
        page
    }

    /// Puts what the finder shows in the fields, where it isn't what they say already.
    fn follow_finder(&mut self, cx: &mut Context<Self>) {
        let finder = self.finder.read(cx);
        let text = finder.filter().map(|filter| filter.text.clone());
        let name = finder.entry().map(|entry| entry.name.clone());
        for (field, text) in [(&self.search, text), (&self.name, name)] {
            if let Some(text) = text.filter(|text| text != field.read(cx).text()) {
                field.update(cx, |field, cx| field.set_text(text, cx));
            }
        }
        self.update_listed(cx);
    }

    pub(super) fn sort_by(&mut self, sort: Sort, cx: &mut Context<Self>) {
        self.sort = sort;
        self.update_listed(cx);
    }

    /// Changes what narrows the list.
    pub(super) fn narrow(&self, change: impl FnOnce(&mut Filter), cx: &mut Context<Self>) {
        self.finder
            .update(cx, |finder, cx| finder.change(change, cx));
    }

    pub fn now(&self, cx: &App) -> SystemTime {
        self.projects.read(cx).now()
    }

    /// Whether the page shows For you's groups instead of one list.
    pub fn lists_groups(&self, cx: &App) -> bool {
        self.finder.read(cx).place() == Place::ForYou
    }

    /// Works out which pull requests the list shows, in its order.
    fn update_listed(&mut self, cx: &mut Context<Self>) {
        let finder = self.finder.read(cx);
        let open = finder.open();
        let moved = finder.place() != self.place;
        self.place = finder.place();
        let list = self.lists.entry(self.place).or_default();
        let filter = finder.filter().cloned().unwrap_or_default();
        let narrowed = !filter.finds_same_as(&list.filter) || self.sort != list.sort;
        if narrowed {
            list.glide.jump_to(Pixels::ZERO);
            list.filter = filter;
            list.sort = self.sort;
        }
        self.listed = match finder.filter() {
            Some(filter) => (0..open.len())
                .filter(|&index| filter.matches(&open[index]))
                .collect(),
            None => Vec::new(),
        };
        if self.sort == Sort::Lines {
            self.listed.sort_by_key(|&index| open[index].lines());
        }
        // A row that's gone never says the pointer left it.
        if moved || narrowed {
            self.hovered = None;
            self.hovered_row.take_if(|row| {
                moved || !(self.listed.iter()).any(|&index| open[index].number == row.number)
            });
        }
        cx.notify();
    }

    fn list(&mut self, cx: &mut Context<Self>) -> Div {
        let place = self.place;
        let list = self.lists.entry(place).or_default();
        let body = div().relative().flex_1().min_h_0();
        if self.listed.is_empty() {
            return body.child(nothing("Nothing matches", cx));
        }
        let id = SharedString::from(format!("{place:?}"));
        body.child(
            uniform_list(
                id,
                self.listed.len(),
                cx.processor(|page, range, _, cx| page.rows(range, cx)),
            )
            .size_full()
            .track_scroll(&list.scroll),
        )
        .child(wheel_layer(&list.glide, cx))
    }

    fn rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Div> {
        let open = self.finder.read(cx).open();
        range
            .filter_map(|at| {
                let pull = &open[*self.listed.get(at)?];
                let id = RowId {
                    group: 0,
                    number: pull.number,
                };
                let row = self
                    .row(id, at % 2 == 1, pull, None, cx)
                    .border_x_1()
                    .border_color(cx.theme().colors.border)
                    .when(at + 1 == self.listed.len(), |row| {
                        row.border_b_1().rounded_b(cx.density().radius_lg)
                    });
                // The list lays each row out on its own, without the margins that center one.
                Some(
                    div()
                        .flex()
                        .w_full()
                        .justify_center()
                        .child(centered().child(row)),
                )
            })
            .collect()
    }
}

/// Goes over rows that `glide` scrolls. The one under the pointer moves out from under what it
/// shows, so that closes.
pub(super) fn wheel_layer(glide: &SmoothScroll, cx: &Context<Page>) -> impl IntoElement {
    glide.wheel_layer_then(
        cx,
        cx.listener(|page, _: &ScrollEvent, _, cx| {
            page.hovered = None;
            cx.notify();
        }),
    )
}

/// Holds a part of the page at a width that keeps a row's ends close enough to read across, with
/// the rest of a wide window empty on both sides.
pub(super) fn centered() -> Div {
    div()
        .flex()
        .flex_none()
        .flex_col()
        .w_full()
        .max_w(WIDEST)
        .mx_auto()
        .px_5()
}

/// Stands in for the rows when there aren't any.
pub(super) fn nothing(says: &'static str, cx: &App) -> Div {
    div()
        .flex()
        .justify_center()
        .pt_12()
        .typeset(cx.density().body)
        .text_color(cx.theme().colors.text_muted)
        .child(says)
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = Dp::from_pixels(window.viewport_size().width, window.rem_size());
        self.columns.fit(Fit::of(width, cx.density()));
        let read = self.finder.read(cx).pulls().is_some();
        let none = read && self.finder.read(cx).open().is_empty();
        let groups = self.lists_groups(cx);
        let page = div()
            .id("pull-requests")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::pick_found))
            .on_action(popover::close_on_escape::<Menu, _>(cx))
            .flex()
            .flex_1()
            .flex_col()
            .min_w_0()
            .bg(cx.theme().colors.surface_app)
            .child(centered().child(self.header(cx)));
        let page = match groups || none {
            true => page,
            false => page
                .child(centered().child(self.filter_bar(window, cx)))
                .child(
                    centered().child(
                        self.headings(0, "Title", false, cx)
                            .h(cx.density().row_height + dp(4.))
                            .pl_6()
                            .rounded_t(cx.density().radius_lg)
                            .border_1()
                            .border_color(cx.theme().colors.border),
                    ),
                ),
        };
        match (read, groups) {
            (false, _) => page.child(div().flex_1().min_h_0().child(PanelMessage::loading(
                "reading-pull-requests",
                "Reading pull requests",
            ))),
            (true, true) => page.child(self.groups(cx)),
            (true, false) if none => page.child(nothing("No open pull requests", cx)),
            (true, false) => page.child(self.list(cx)),
        }
    }
}

#[cfg(test)]
mod tests;
