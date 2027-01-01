//! What language servers say in the title bar, such as that the project's build failed: a strip of
//! items, each after its server's name, and a card under it that lists them all with what there is
//! to read about each and to do about it. The strip takes only the room Tarkka's own controls leave
//! in the title bar, so it names fewer items as that shrinks, and goes when there's none.

use std::{cmp::Reverse, rc::Rc};

use gpui::{
    AnyElement, App, ClickEvent, Div, Pixels, SharedString, Window, container_query, div,
    prelude::*,
};
use markdown::Document;
use theme::{ActiveTheme, Dp, HAIRLINE, IconSize, Typeset, dp};

use crate::{
    Button, Callback, CopyButton, DrawnApart as _, FadeText, Icon, IconName, MarkdownText, Opened,
    Tone, callback,
    menu::{Around, OpensMenu as _, menu_around, menu_divider, menu_section, pick},
    natural_width,
    tooltip::text_tooltip,
};

/// Wide enough for a build's error to read well.
const CARD_WIDTH: Dp = dp(480.);
/// More in the card than this scrolls, so what a build said doesn't take the whole window.
const TALLEST_ROWS: Dp = dp(420.);
/// Left beside the card in a window narrower than it.
const CARD_MARGIN: Dp = dp(8.);
/// Past this, an item's name and label fade out, so none pushes the rest of the bar away.
const WIDEST: Dp = dp(200.);
/// Around a row of the card, and between its icon and the rest.
const PADDING: Dp = dp(8.);
const GAP: Dp = dp(8.);
/// A row's label, as tall as the buttons beside it.
const HEAD: Dp = dp(24.);
/// How many items the strip names where there's room. In less it names fewer, and with none it has
/// only the first one's icon.
const NAMED: usize = 2;

/// The items one server shows.
#[derive(Clone)]
pub struct ItemGroup {
    /// What the server is called.
    pub server: SharedString,
    /// At least one.
    pub items: Vec<ServerItem>,
}

#[derive(Clone)]
pub struct ServerItem {
    pub label: SharedString,
    /// What it leads with, or `None` for its tone's mark.
    pub icon: Option<IconName>,
    pub tone: Tone,
    /// The Markdown there is to read about it, as it was written, to copy, and read.
    pub description: Option<(SharedString, Rc<Document>)>,
    /// What its buttons say.
    pub actions: Vec<SharedString>,
}

/// An action clicked, by its place among those of its item, the item's among its server's and the
/// server's among the groups, all as [`ServerItems::new`] was given them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClickedAction {
    pub group: usize,
    pub item: usize,
    pub action: usize,
}

impl ServerItem {
    fn icon(&self, cx: &App) -> Icon {
        let colors = &cx.theme().colors;
        let (mark, hue) = (self.tone.mark(colors)).unwrap_or((IconName::Box, colors.text_faint));
        Icon::new(self.icon.unwrap_or(mark))
            .size(IconSize::Medium)
            .color(hue)
    }
}

/// Puts an error before a warning, and either before the rest.
fn urgency(tone: Tone) -> usize {
    match tone {
        Tone::Error => 2,
        Tone::Warning => 1,
        Tone::Neutral | Tone::Success => 0,
    }
}

#[derive(Clone, IntoElement)]
pub struct ServerItems {
    groups: Vec<ItemGroup>,
    named: usize,
    opened: Option<Opened>,
    on_open: Option<Callback<()>>,
    on_action: Option<Callback<ClickedAction>>,
    on_close: Option<Callback<()>>,
}

impl ServerItems {
    /// For at least one server. Each one's items show errors first and then warnings.
    pub fn new(groups: Vec<ItemGroup>) -> Self {
        Self {
            groups,
            named: NAMED,
            opened: None,
            on_open: None,
            on_action: None,
            on_close: None,
        }
    }

    /// The strip in a row beside controls that keep their width. It names the most urgent items
    /// there's room for in what they leave and counts the rest, and isn't drawn without room for an
    /// icon.
    pub(crate) fn in_room_left(
        self,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let naming = |named| {
            let mut items = self.clone();
            items.named = named;
            items
        };
        let options: Vec<_> = (0..=NAMED).rev().map(naming).collect();
        let widest = options.iter().map(|items| items.width(window, cx));
        let widest = widest.fold(Pixels::ZERO, Pixels::max);
        container_query(move |room, window, cx| {
            let fits = |items: &ServerItems| items.width(window, cx) <= room.width;
            strip_row()
                .size_full()
                .children(options.into_iter().find(fits))
        })
        .h(cx.density().title_button_height)
        // From nothing up to its width, so it takes no room from the rest.
        .w_auto()
        .flex_1()
        .min_w_0()
        .max_w(widest)
    }

    /// How wide the strip is, as the title bar draws it.
    fn width(&self, window: &mut Window, cx: &mut App) -> Pixels {
        let closed = self.clone().opened(None);
        let font = cx.theme().fonts.ui.clone();
        natural_width(strip_row().font_family(font).child(closed), window, cx).ceil()
    }

    /// Shows the card open, or closed for `None`. Its owner keeps whether it's open.
    pub fn opened(mut self, opened: Option<Opened>) -> Self {
        self.opened = opened;
        self
    }

    /// Called on a click while the card is closed.
    pub fn on_open(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(callback(handler));
        self
    }

    /// Called with the action clicked in the card, before `on_close`.
    pub fn on_action(
        mut self,
        handler: impl Fn(ClickedAction, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }

    /// Called on a click outside the card, and after one on an action.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }

    /// Every item with its server's name, the most urgent first.
    fn by_urgency(&self) -> Vec<(&SharedString, &ServerItem)> {
        let mut items: Vec<_> = (self.groups.iter())
            .flat_map(|group| group.items.iter().map(|item| (&group.server, item)))
            .collect();
        items.sort_by_key(|(_, item)| Reverse(urgency(item.tone)));
        items
    }

    fn card(&self, opened: Opened, width: Pixels, window: &Window, cx: &App) -> AnyElement {
        let mut rows = Vec::new();
        for (at, group) in self.groups.iter().enumerate() {
            if at > 0 {
                rows.push(menu_divider(cx));
            }
            rows.push(menu_section(group.server.clone(), cx));
            let mut items: Vec<_> = group.items.iter().enumerate().collect();
            items.sort_by_key(|(_, item)| Reverse(urgency(item.tone)));
            let items = items.into_iter();
            rows.extend(items.map(|(index, item)| self.row((at, index), item, width, window, cx)));
        }
        let around = Around {
            tallest_rows: Some(TALLEST_ROWS),
            width: Some(width),
            ..Around::default()
        };
        menu_around(around, rows, opened.focus, self.on_close.clone()).into_any_element()
    }

    /// In a card `width` wide, the item at `index` of the group at `group`.
    fn row(
        &self,
        (group, index): (usize, usize),
        item: &ServerItem,
        width: Pixels,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let label = item.label.clone();
        let actions = item.actions.iter().enumerate().map(|(action, label)| {
            let clicked = ClickedAction {
                group,
                item: index,
                action,
            };
            let act = pick(clicked, &self.on_action, &self.on_close);
            Button::new(("action", action), label.clone())
                .small()
                .on_click(move |window, cx| act(&ClickEvent::default(), window, cx))
        });
        let copy = item.description.as_ref().map(|(written, _)| {
            CopyButton::new("copy", format!("{label}\n\n{}", written.trim())).look(|button| {
                button
                    .size(dp(20.))
                    .on_selected()
                    .color(|colors| colors.text_faint)
            })
        });
        // What the row's icon, its gap and the padding around it and the rows leave.
        let around = density.icon(IconSize::Medium) + GAP + (PADDING + dp(4.)) * 2.;
        let inside = width - around.to_pixels(window.rem_size()) - HAIRLINE * 2.;
        let description = item.description.as_ref().map(|(_, document)| {
            MarkdownText::new("description", document.clone(), inside).small()
        });
        let head = div()
            .flex()
            .items_start()
            .gap_2()
            .child(
                // The buttons go under a label there's no room beside.
                div()
                    .flex()
                    .flex_wrap()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .justify_between()
                    .gap_x_2()
                    .gap_y_1()
                    .child(
                        div()
                            .min_w_0()
                            .min_h(HEAD)
                            .flex()
                            .items_center()
                            .typeset(density.body)
                            .text_color(colors.text_strong)
                            .child(label.clone()),
                    )
                    .child(div().flex().flex_wrap().gap_1().children(actions)),
            )
            .children(copy.map(|copy| div().flex().items_center().h(HEAD).child(copy)));
        div()
            .id(SharedString::from(format!("item-{group}-{index}")))
            .debug_selector(|| format!("server-item-row:{label}"))
            .flex()
            .items_start()
            .gap(GAP)
            .px(PADDING)
            .pb_1p5()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(HEAD)
                    .child(item.icon(cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(head)
                    .children(description),
            )
            .into_any_element()
    }
}

impl RenderOnce for ServerItems {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rem = window.rem_size();
        let frame = window.client_inset().unwrap_or_default();
        let room = window.viewport_size().width - (frame + CARD_MARGIN.to_pixels(rem)) * 2.;
        let width = CARD_WIDTH.to_pixels(rem).min(room);
        let card = (self.opened.clone()).map(|opened| self.card(opened, width, window, cx));
        let open = card.is_some();
        let items = self.by_urgency();
        let more = items.len().saturating_sub(self.named.max(1));
        let tooltip = items.first().map(|(server, item)| {
            let others = match items.len() - 1 {
                0 => String::new(),
                others => format!(", and {others} more"),
            };
            text_tooltip(format!("{server}: {}{others}", item.label).into())
        });
        let colors = &cx.theme().colors;
        let density = cx.density();
        let shown = items[..items.len() - more].iter().map(|(server, item)| {
            let label = item.label.clone();
            div()
                .debug_selector(|| format!("server-item:{label}"))
                .flex()
                .items_center()
                .gap_1p5()
                .child(item.icon(cx))
                .when(self.named > 0, |shown| {
                    shown.child(div().max_w(WIDEST).child(FadeText::new(
                        format!("{server}: {label}"),
                        match open {
                            true => |colors| colors.surface_selected,
                            false => |colors| colors.surface_panel,
                        },
                    )))
                })
        });
        div()
            .id("server-items")
            .debug_selector(|| "server-items".into())
            .occlude()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(density.title_button_height)
            .px_2()
            .rounded(density.radius_md)
            .typeset(density.small)
            .text_color(colors.text_muted)
            .children(shown)
            .when(more > 0, |strip| {
                let count = div().text_color(colors.text_faint);
                strip.child(count.child(format!("+{more}")))
            })
            .when_some(tooltip.filter(|_| !open), |strip, tooltip| {
                strip.with_tooltip(tooltip)
            })
            .opens_menu(open, |colors| colors.surface_hover, self.on_open, cx)
            .children(card)
    }
}

fn strip_row() -> Div {
    div().flex().items_center().justify_end()
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
