//! A raised list of options that asks to close on a click outside it. A dropdown's hangs on
//! the control that owns it, with a check on the current option, and a context menu's opens at the
//! pointer.

use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, Pixels, ScrollHandle, SharedString,
    Stateful, Window, div, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, Shadow, Typeset, dp};

use crate::{
    Callback, Icon, IconName, Kbd, OnClick as _, fade_text::scroll_fades, hanging::hanging,
};

/// The key context of a menu, which has it while it's focused. Its owner binds the keys.
pub const MENU_CONTEXT: &str = "Menu";

/// Wide enough for a dropdown's options and the controls that open it to line up.
pub(crate) const MIN_WIDTH: Dp = dp(160.);
/// Past this, an option's trailing text fades out.
const MAX_WIDTH: Dp = dp(320.);
const CHECK: IconSize = IconSize::Medium;

/// How a menu shows while it's open. The view that opens it decides both, and a mock sets them
/// without input.
#[derive(Clone, Default)]
pub struct Opened {
    /// Focused while it's open, so its owner's key bindings reach it first. A mock has none.
    pub focus: Option<FocusHandle>,
    /// The row filled as if the pointer were on it.
    pub highlighted: Option<usize>,
}

impl Opened {
    /// Open with the row at `highlighted` filled and no focus, as a mock shows it.
    pub fn highlighting(highlighted: Option<usize>) -> Self {
        Self {
            focus: None,
            highlighted,
        }
    }
}

/// A control that opens a menu.
pub trait OpensMenu: StatefulInteractiveElement + Styled {
    /// Closed, it fills with `hover` under the pointer, and a click calls `on_open`. Open, it
    /// stays filled and takes no click: that's outside the menu, which closes it.
    fn opens_menu(
        self,
        open: bool,
        hover: ColorRole,
        on_open: Option<Callback<()>>,
        cx: &App,
    ) -> Self {
        let colors = &cx.theme().colors;
        match open {
            true => self.bg(colors.surface_selected),
            false => self
                .hover(|control| control.bg(hover(colors)))
                .on_click_callback(on_open),
        }
    }
}

impl<E: StatefulInteractiveElement + Styled> OpensMenu for E {}

/// The menu of the control it's a child of. Rows it has no room for scroll. `on_close` runs on a
/// click outside.
pub(crate) fn menu(
    rows: Vec<AnyElement>,
    focus: Option<FocusHandle>,
    on_close: Option<Callback<()>>,
) -> impl IntoElement {
    menu_around(Around::default(), rows, focus, on_close)
}

/// What stays in a menu when its rows scroll.
#[derive(Default)]
pub(crate) struct Around {
    pub head: Option<AnyElement>,
    /// Under the rows, after a line.
    pub foot: Option<AnyElement>,
    /// Rows taller than this together scroll, even with room for more of them.
    pub tallest_rows: Option<Dp>,
    /// Exactly this wide, for rows of text that wraps, rather than as wide as its rows.
    pub width: Option<Pixels>,
}

/// [`menu`] with `around` over and under its rows.
pub(crate) fn menu_around(
    around: Around,
    rows: Vec<AnyElement>,
    focus: Option<FocusHandle>,
    on_close: Option<Callback<()>>,
) -> impl IntoElement {
    hanging(move |tallest, window, cx| {
        let scroll = window
            .use_keyed_state("menu-scroll", cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let background = cx.theme().colors.surface_raised;
        let list = div()
            .id("menu-rows")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .px_1()
            .pt_1()
            .children(rows);
        // Only as far in as the rows are.
        let fades = scroll_fades(&scroll, background, dp(4.)).bottom_1();
        surface(focus, on_close, cx)
            .flex()
            .flex_col()
            .max_h(tallest)
            .when_some(around.width, |menu, width| menu.w(width).max_w(width))
            .children(
                around
                    .head
                    .map(|head| div().flex_none().px_1().pt_1().child(head)),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .when_some(around.tallest_rows, |rows, tallest| rows.max_h(tallest))
                    .pb_1()
                    .child(list)
                    .child(fades),
            )
            .children(around.foot.map(|foot| {
                div()
                    .flex_none()
                    .px_1()
                    .pb_1()
                    .child(menu_divider(cx))
                    .child(foot)
            }))
            .into_any_element()
    })
}

/// The raised box a menu's rows sit in, wherever it's placed, holding `focus` while it's open.
/// `on_close` runs on a click outside.
pub(crate) fn menu_surface(
    rows: impl IntoIterator<Item = AnyElement>,
    focus: Option<FocusHandle>,
    on_close: Option<Callback<()>>,
    cx: &App,
) -> Stateful<Div> {
    surface(focus, on_close, cx).p_1().children(rows)
}

fn surface(focus: Option<FocusHandle>, on_close: Option<Callback<()>>, cx: &App) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let density = cx.density();
    div()
        .id("menu")
        .debug_selector(|| "menu".into())
        .occlude()
        .min_w(MIN_WIDTH)
        .max_w(MAX_WIDTH)
        .rounded(density.radius_lg)
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface_raised)
        .shadow(Shadow::Medium.layers(cx))
        .typeset(density.body)
        .key_context(MENU_CONTEXT)
        .when_some(focus, |surface, focus| surface.track_focus(&focus))
        .on_mouse_down_out(move |_, window, cx| {
            if let Some(on_close) = &on_close {
                on_close((), window, cx)
            }
        })
}

/// A click on a row: `on_pick` with `value`, then `on_close`.
pub(crate) fn pick<T: Clone + 'static>(
    value: T,
    on_pick: &Option<Callback<T>>,
    on_close: &Option<Callback<()>>,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let on_pick = on_pick.clone();
    let on_close = on_close.clone();
    move |_, window, cx| {
        cx.stop_propagation();
        if let Some(on_pick) = &on_pick {
            on_pick(value.clone(), window, cx)
        }
        if let Some(on_close) = &on_close {
            on_close((), window, cx)
        }
    }
}

/// One action in an [`ActionMenu`](crate::ActionMenu) or a [`ContextMenu`](crate::ContextMenu).
pub struct MenuAction {
    icon: IconName,
    icon_color: Option<ColorRole>,
    label: SharedString,
    enabled: bool,
    why: Option<SharedString>,
    divided: bool,
    keys: Option<SharedString>,
}

impl MenuAction {
    pub fn new(icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            icon,
            icon_color: None,
            label: label.into(),
            enabled: true,
            why: None,
            divided: false,
            keys: None,
        }
    }

    /// The icon's color role, for one that says something. Grayed out, it loses it.
    pub fn icon_color(mut self, color: ColorRole) -> Self {
        self.icon_color = Some(color);
        self
    }

    /// Grays the action out and ignores clicks on it, with `why` under it.
    pub fn unavailable(mut self, why: Option<impl Into<SharedString>>) -> Self {
        self.why = why.map(Into::into);
        self.enabled = self.why.is_none();
        self
    }

    /// Grays the action out and ignores clicks on it unless `enabled`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Puts a line above it, to start a group.
    pub fn divided(mut self) -> Self {
        self.divided = true;
        self
    }

    /// Shows the shortcut that does the same.
    pub fn keys(mut self, keys: Option<SharedString>) -> Self {
        self.keys = keys;
        self
    }
}

impl<S: Into<SharedString>> From<(IconName, S)> for MenuAction {
    fn from((icon, label): (IconName, S)) -> Self {
        Self::new(icon, label)
    }
}

/// The rows of `actions`, the one at `highlighted` filled, each with the id `id` gives its index.
/// A click on one that's enabled is a [`pick`] of its index.
pub(crate) fn action_rows(
    actions: Vec<MenuAction>,
    highlighted: Option<usize>,
    id: impl Fn(usize) -> ElementId,
    on_pick: &Option<Callback<usize>>,
    on_close: &Option<Callback<()>>,
    cx: &App,
) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    for (index, action) in actions.into_iter().enumerate() {
        if action.divided {
            rows.push(menu_divider(cx));
        }
        rows.push(if action.enabled {
            let label = action.label.clone();
            menu_row(
                id(index),
                match action.icon_color {
                    Some(color) => Leading::Colored(action.icon, color),
                    None => Leading::Icon(action.icon),
                },
                highlighted == Some(index),
                cx,
            )
            .debug_selector(|| format!("menu-item:{label}"))
            .child(action.label)
            .children(
                (action.keys).map(|keys| div().flex().flex_1().justify_end().child(Kbd::new(keys))),
            )
            .on_click(pick(index, on_pick, on_close))
            .into_any_element()
        } else {
            unavailable_row(id(index), action, cx)
        });
    }
    rows
}

fn unavailable_row(id: ElementId, action: MenuAction, cx: &App) -> AnyElement {
    let label = action.label.clone();
    let colors = &cx.theme().colors;
    let density = cx.density();
    let row = div()
        .flex()
        .items_center()
        .gap_2()
        .h(density.row_height)
        .px_2()
        .whitespace_nowrap()
        .text_color(colors.text_disabled)
        .child(
            Icon::new(action.icon)
                .size(CHECK)
                .color(colors.text_disabled),
        )
        .child(action.label);
    // Under the label, past the icon and the gap after it.
    let why = action.why.map(|why| {
        div()
            .pl(density.icon(CHECK) + dp(16.))
            .pr_2()
            .pb_1p5()
            .mt_neg_1()
            .typeset(density.small)
            .text_color(colors.text_faint)
            .child(why)
    });
    div()
        .debug_selector(|| format!("menu-unavailable:{label}"))
        .id(id)
        .child(row)
        .children(why)
        .into_any_element()
}

/// What leads an option, in a column of its own so the labels line up.
pub(crate) enum Leading {
    /// The current option, drawn in `text_strong`.
    Check,
    Blank,
    /// An action rather than a value, such as editing the options.
    Icon(IconName),
    Colored(IconName, ColorRole),
}

/// One option: its leading mark, then whatever the caller adds after it.
pub(crate) fn menu_row(
    id: impl Into<ElementId>,
    leading: Leading,
    hovered: bool,
    cx: &App,
) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let density = cx.density();
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .h(density.row_height)
        .px_2()
        .rounded(density.radius_sm)
        .whitespace_nowrap()
        .text_color(match leading {
            Leading::Check => colors.text_strong,
            _ => colors.text,
        })
        .when(hovered, |row| row.bg(colors.surface_selected))
        .hover(|row| row.bg(colors.surface_selected))
        .child(match leading {
            Leading::Check => Icon::new(IconName::Check)
                .size(CHECK)
                .color(colors.text_strong)
                .into_any_element(),
            Leading::Blank => div()
                .flex_none()
                .size(density.icon(CHECK))
                .into_any_element(),
            Leading::Icon(icon) => Icon::new(icon)
                .size(CHECK)
                .color(colors.text_faint)
                .into_any_element(),
            Leading::Colored(icon, color) => Icon::new(icon)
                .size(CHECK)
                .color(color(colors))
                .into_any_element(),
        })
}

/// Names the options under it, such as Saved.
pub(crate) fn menu_section(name: impl Into<SharedString>, cx: &App) -> AnyElement {
    let colors = &cx.theme().colors;
    let density = cx.density();
    div()
        .pt_1p5()
        .pb_0p5()
        .px_2()
        .typeset(density.label)
        .text_color(colors.text_faint)
        .child(name.into())
        .into_any_element()
}

/// A line between groups of options, edge to edge.
pub(crate) fn menu_divider(cx: &App) -> AnyElement {
    div()
        .h(theme::HAIRLINE)
        .my_1()
        .mx_neg_1()
        .bg(cx.theme().colors.border_subtle)
        .into_any_element()
}
