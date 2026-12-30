//! A button with an arrow at its end that opens a menu of related actions.

use gpui::{App, Window, div, prelude::*};
use theme::{ActiveTheme, HAIRLINE, IconSize, dp};

use crate::{
    ActionMenu, Button, ButtonStyle, Callback, Icon, IconName, MenuAction, Opened, button::Joined,
    callback, menu::OpensMenu as _,
};

#[derive(IntoElement)]
pub struct SplitButton {
    button: Button,
    actions: Vec<MenuAction>,
    opened: Option<Opened>,
    on_open: Option<Callback<()>>,
    on_pick: Option<Callback<usize>>,
    on_close: Option<Callback<()>>,
}

impl SplitButton {
    /// `button` takes the outlined style. There's no arrow without any `actions`, and it can't be
    /// opened while the button is busy.
    pub fn new(button: Button, actions: impl IntoIterator<Item = MenuAction>) -> Self {
        Self {
            button: button.style(ButtonStyle::Outline),
            actions: actions.into_iter().collect(),
            opened: None,
            on_open: None,
            on_pick: None,
            on_close: None,
        }
    }

    /// Shows the menu open, or closed for `None`. Its owner keeps whether it's open.
    pub fn opened(mut self, opened: Option<Opened>) -> Self {
        self.opened = opened;
        self
    }

    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(callback(handler));
        self
    }

    /// Called with the index of the action clicked, before `on_close`.
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(std::rc::Rc::new(handler));
        self
    }

    /// Called on a click outside the menu, and after a pick.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }
}

impl RenderOnce for SplitButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Button { busy, disabled, .. } = self.button;
        let mut button = self.button;
        let whole = div().relative().flex().flex_none();
        if self.actions.is_empty() {
            return whole.child(button);
        }
        button.joined = Some(Joined {
            first: true,
            last: false,
            edge: false,
        });
        let colors = &cx.theme().colors;
        let density = cx.density();
        let open = self.opened.is_some();
        let arrow = div()
            .id("more")
            .debug_selector(|| "more-actions".into())
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w(dp(28.))
            .rounded_r(density.radius_md)
            .border_y_1()
            .border_r_1()
            .border_color(match disabled {
                true => colors.border_subtle,
                false => colors.text_muted,
            })
            .bg(colors.surface_raised)
            .when(!busy, |arrow| {
                arrow.opens_menu(open, |colors| colors.surface_selected, self.on_open, cx)
            })
            .child(
                Icon::new(IconName::ChevronDown)
                    .size(IconSize::Small)
                    .color(match busy {
                        true => colors.text_disabled,
                        false => colors.text_strong,
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_1p5()
                    .bottom_1p5()
                    .w(HAIRLINE)
                    .bg(colors.border),
            );
        let menu = self.opened.map(|opened| {
            let menu = ActionMenu::new("more-actions", self.actions).opened(opened);
            let menu = match self.on_pick {
                Some(on_pick) => menu.on_pick(move |at, window, cx| on_pick(at, window, cx)),
                None => menu,
            };
            match self.on_close {
                Some(on_close) => menu.on_close(move |window, cx| on_close((), window, cx)),
                None => menu,
            }
        });
        whole.child(button).child(arrow).children(menu)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
