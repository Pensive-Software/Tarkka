//! One filter in a bar of them: a button that names what it filters by, or the value it's set to
//! with a button to clear it, and the menu of values under it.

use std::rc::Rc;

use gpui::{AnyElement, App, ElementId, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use crate::{
    Callback, Icon, IconName, ListRow, OnClick as _, Opened, callback, child_id,
    menu::{Leading, menu, menu_divider, menu_row, pick},
};

/// A value the filter can take.
pub struct FilterChoice {
    pub label: SharedString,
    /// What it looks like in the list, such as a person's picture.
    pub mark: Option<AnyElement>,
    pub chosen: bool,
}

#[derive(IntoElement)]
pub struct FilterMenu {
    id: ElementId,
    name: SharedString,
    value: Option<SharedString>,
    choices: Vec<FilterChoice>,
    find: Option<AnyElement>,
    below: Option<AnyElement>,
    opened: Option<Opened>,
    on_open: Option<Callback<()>>,
    on_close: Option<Callback<()>>,
    on_pick: Option<Callback<usize>>,
    on_clear: Option<Callback<()>>,
}

impl FilterMenu {
    /// A filter by `name`, such as Author, set to nothing.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            value: None,
            choices: Vec::new(),
            find: None,
            below: None,
            opened: None,
            on_open: None,
            on_close: None,
            on_pick: None,
            on_clear: None,
        }
    }

    /// What it's set to, shown in place of its name.
    pub fn value(mut self, value: Option<SharedString>) -> Self {
        self.value = value;
        self
    }

    /// Opens its menu on `choices`.
    pub fn opened(mut self, opened: Opened, choices: Vec<FilterChoice>) -> Self {
        self.opened = Some(opened);
        self.choices = choices;
        self
    }

    /// A field at the top of the menu that narrows the choices.
    pub fn find(mut self, field: Option<impl IntoElement>) -> Self {
        self.find = field.map(IntoElement::into_any_element);
        self
    }

    /// What follows the choices, after a line.
    pub fn below(mut self, below: Option<impl IntoElement>) -> Self {
        self.below = below.map(IntoElement::into_any_element);
        self
    }

    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(callback(handler));
        self
    }

    /// Called on a click outside the menu, and after a pick.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }

    /// Called with the index of the choice clicked.
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }

    pub fn on_clear(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_clear = Some(callback(handler));
        self
    }
}

impl RenderOnce for FilterMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.opened.is_some();
        let menu = self.opened.map(|opened| {
            let colors = &cx.theme().colors;
            let density = cx.density();
            let field = self.find.map(|field| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h(density.row_height)
                    .mb_1()
                    .px_2()
                    .rounded(density.radius_sm)
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.surface_app)
                    .typeset(density.small)
                    .child(
                        Icon::new(IconName::Search)
                            .size(IconSize::Small)
                            .color(colors.text_faint),
                    )
                    .child(div().flex_1().min_w_0().child(field))
                    .into_any_element()
            });
            let choices = self.choices.into_iter().enumerate().map(|(index, choice)| {
                let leading = if choice.chosen {
                    Leading::Check
                } else {
                    Leading::Blank
                };
                let label = choice.label.clone();
                menu_row(index, leading, opened.highlighted == Some(index), cx)
                    .debug_selector(|| format!("menu-item:{label}"))
                    .pr_4()
                    .children(choice.mark.map(|mark| {
                        div()
                            .flex()
                            .flex_none()
                            .justify_center()
                            .w(ListRow::mark(density) + dp(2.))
                            .child(mark)
                    }))
                    .child(choice.label)
                    .on_click(pick(index, &self.on_pick, &self.on_close))
                    .into_any_element()
            });
            let below = self
                .below
                .into_iter()
                .flat_map(|below| [menu_divider(cx), below]);
            let rows: Vec<_> = field.into_iter().chain(choices).chain(below).collect();
            menu(rows, opened.focus, self.on_close, cx)
        });
        let colors = &cx.theme().colors;
        let density = cx.density();
        let clear = child_id(&self.id, "clear");
        let set = self.value.is_some();
        let name = self.name.clone();
        div()
            .debug_selector(|| format!("filter:{name}"))
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(density.row_height)
            .px_2p5()
            .rounded(density.radius_md)
            .typeset(density.body)
            .whitespace_nowrap()
            .map(|button| match set || open {
                true => button.bg(colors.surface_selected),
                false => button.hover(|button| button.bg(colors.surface_raised)),
            })
            .text_color(match set {
                true => colors.text_strong,
                false => colors.text_muted,
            })
            .child(self.value.unwrap_or(self.name))
            .child(match set {
                true => div()
                    .debug_selector(|| format!("clear:{name}"))
                    .id(clear)
                    .p_0p5()
                    .rounded(density.radius_sm)
                    .hover(|clear| clear.bg(colors.border))
                    .child(
                        Icon::new(IconName::X)
                            .size(IconSize::Small)
                            .color(colors.text_muted),
                    )
                    .on_click_callback(self.on_clear)
                    .into_any_element(),
                false => Icon::new(IconName::ChevronDown)
                    .size(IconSize::Small)
                    .color(colors.text_faint)
                    .into_any_element(),
            })
            .children(menu)
            // While it's open, a click here is outside the menu, which closes it.
            .when(!open, |button| button.on_click_callback(self.on_open))
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::Avatar;

    fn author(value: Option<&'static str>) -> FilterMenu {
        FilterMenu::new("author", "Author").value(value.map(Into::into))
    }
    fn choices() -> Vec<FilterChoice> {
        ["leif", "ragna", "maren"]
            .into_iter()
            .map(|name| FilterChoice {
                label: name.into(),
                mark: Some(Avatar::new(name).small().into_any_element()),
                chosen: name == "ragna",
            })
            .collect()
    }

    vec![
        mock::Mock::component("filter_menu", "gallery", || {
            let open = author(Some("ragna"))
                .opened(Opened::highlighting(Some(0)), choices())
                .find(Some("Find"));
            crate::Gallery::new("FilterMenu")
                .section(
                    "States",
                    [
                        ("Not set", author(None).into_any_element()),
                        ("Set", author(Some("ragna")).into_any_element()),
                        (
                            "Open",
                            // Room for the menu, which hangs under the button.
                            div()
                                .w(dp(200.))
                                .h(dp(190.))
                                .flex()
                                .items_start()
                                .child(open)
                                .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(640., 340.),
    ]
}
