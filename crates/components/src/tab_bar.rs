//! The row of open tabs above the main view: one line that scrolls sideways and fades at an edge
//! with more tabs past it, and controls of the selected tab's at its end. A tab drags along its
//! row or into another bar's, and the row makes room where it will land.

use std::{rc::Rc, time::Duration};

use gpui::{
    Animation, AnimationExt, AnyElement, App, Context, ElementId, MouseButton, Pixels, Point,
    ScrollHandle, SharedString, Window, canvas, div, ease_out_quint, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, Shadow, Typeset, dp};

use crate::{
    Callback, FadeText, Icon, IconName, ListRow, OnClick, callback, child_id,
    fade_text::{Edge, FADE, paint_fade},
    tooltip::text_tooltip,
};

/// How long the room for a dragged tab takes to open or close.
const ROOM: Duration = Duration::from_millis(120);
/// How far the row scrolls each frame while a dragged tab rests in its fade, about 360 a second.
const SCROLL_STEP: Dp = dp(6.);
/// The space between two tabs.
const GAP: Dp = dp(2.);

#[derive(IntoElement)]
pub struct TabBar {
    id: ElementId,
    tabs: Vec<Tab>,
    selected: Option<usize>,
    quiet: bool,
    trailing: Option<AnyElement>,
    shift_closes: bool,
    held: Option<usize>,
    landing: Option<(usize, Dp)>,
    on_select: Option<Callback<usize>>,
    on_close: Option<Callback<usize>>,
    on_keep: Option<Callback<usize>>,
    on_menu: Option<Callback<(usize, Point<Pixels>)>>,
    on_lift: Option<Callback<usize>>,
    on_drop: Option<Callback<usize>>,
}

/// One tab: a leading icon, a name, and what tells it apart from another tab of the same name.
#[derive(Clone)]
pub struct Tab {
    leading: Option<Rc<dyn Fn() -> AnyElement>>,
    label: SharedString,
    detail: Option<Detail>,
    label_color: Option<ColorRole>,
    unsaved: bool,
    preview: bool,
    tooltip: Option<SharedString>,
    hovered: bool,
    close_hovered: bool,
}

#[derive(Clone)]
struct Detail {
    text: SharedString,
    code: bool,
}

/// A tab being dragged from a [`TabBar`], as wide as the room a row makes for it.
#[derive(Clone)]
pub struct DraggedTab {
    width: Pixels,
}

/// What the bar keeps between frames.
struct Kept {
    scroll: ScrollHandle,
    /// The selected tab last scrolled into view, so a tab is only scrolled to when it's newly
    /// selected and the row stays where the wheel left it.
    shown: Option<usize>,
    hovered: Option<usize>,
    /// The room where a dragged tab would land.
    landing: Option<Room>,
    /// The room it would have landed in before, closing as the new one opens.
    closing: Option<Room>,
    /// How many rooms have opened, so each one's animation starts fresh.
    rooms: usize,
    /// Where the pointer is while it drags a tab over the row, which scrolls the row each frame
    /// while it rests in a fade.
    pointer: Option<Point<Pixels>>,
    /// The scrolled row's children as last drawn: a tab by its index, or a room.
    children: Vec<Option<usize>>,
}

/// Space a row makes for a dragged tab.
#[derive(Clone, Copy)]
struct Room {
    /// Its place among the tabs the row shows.
    at: usize,
    width: Pixels,
    id: usize,
    /// Whether it opens over time, rather than being there at once, as it is where a tab was
    /// just picked up.
    opens: bool,
}

impl TabBar {
    pub fn new(id: impl Into<ElementId>, tabs: impl IntoIterator<Item = Tab>) -> Self {
        Self {
            id: id.into(),
            tabs: tabs.into_iter().collect(),
            selected: None,
            quiet: false,
            trailing: None,
            shift_closes: true,
            held: None,
            landing: None,
            on_select: None,
            on_close: None,
            on_keep: None,
            on_menu: None,
            on_lift: None,
            on_drop: None,
        }
    }

    /// The selected tab, scrolled into view whenever it changes.
    pub fn selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    /// Outlines the selected tab rather than filling it, as the half of a split not used last does.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }

    /// Controls at the end of the row, past the tabs, such as the selected file's.
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }

    /// Whether a click with Shift held closes a tab instead of selecting it. On by default.
    pub fn shift_closes(mut self, shift_closes: bool) -> Self {
        self.shift_closes = shift_closes;
        self
    }

    /// Takes the tab at `index` out of the row while it's dragged, as [`TabBar::on_lift`] reported
    /// it.
    pub fn held(mut self, index: Option<usize>) -> Self {
        self.held = index;
        self
    }

    /// Shows room as wide as `width` at `at` among the tabs the row shows, as a tab dragged there
    /// makes, without a pointer, for mocks.
    pub fn landing(mut self, landing: Option<(usize, Dp)>) -> Self {
        self.landing = landing;
        self
    }

    /// Called with a tab's index when it's clicked.
    pub fn on_select(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// Called with a tab's index when its x is clicked, it's middle-clicked, or it's clicked
    /// with Shift held unless [`TabBar::shift_closes`] turned that off.
    pub fn on_close(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// Called with a tab's index when it's double-clicked, such as to keep a preview.
    pub fn on_keep(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_keep = Some(Rc::new(handler));
        self
    }

    /// Called with a tab's index and the pointer's place in the window when it's right-clicked,
    /// such as to open its menu there.
    pub fn on_menu(
        mut self,
        handler: impl Fn((usize, Point<Pixels>), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_menu = Some(Rc::new(handler));
        self
    }

    /// Called with a tab's index when it's picked up to drag. The bar doesn't know which tab it
    /// is once the row changes, so the caller keeps it, and gives its index to [`TabBar::held`].
    pub fn on_lift(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_lift = Some(Rc::new(handler));
        self
    }

    /// Lets the tabs drag, and calls `handler` when a tab is dropped on the row with its place
    /// among the tabs the row shows, which leave out the held one.
    pub fn on_drop(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_drop = Some(Rc::new(handler));
        self
    }
}

impl FluentBuilder for Tab {}

impl Tab {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            leading: None,
            label: label.into(),
            detail: None,
            label_color: None,
            unsaved: false,
            preview: false,
            tooltip: None,
            hovered: false,
            close_hovered: false,
        }
    }

    /// An icon before the name, such as the file's.
    pub fn leading(mut self, leading: impl IntoElement + Clone + 'static) -> Self {
        self.leading = Some(Rc::new(move || leading.clone().into_any_element()));
        self
    }

    /// Faint text after the name, such as the folder of a file whose name another tab shares.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(Detail {
            text: detail.into(),
            code: false,
        });
        self
    }

    /// A commit's short sha after the name, in the code font, for a file as that commit left it.
    pub fn sha(mut self, sha: impl Into<SharedString>) -> Self {
        self.detail = Some(Detail {
            text: sha.into(),
            code: true,
        });
        self
    }

    /// The name's color, such as red for a file with conflicts.
    pub fn label_color(mut self, color: ColorRole) -> Self {
        self.label_color = Some(color);
        self
    }

    /// A dot in place of the x until the pointer rests on the tab.
    pub fn unsaved(mut self, unsaved: bool) -> Self {
        self.unsaved = unsaved;
        self
    }

    /// The name in italics, for a tab the next file opened takes over.
    pub fn preview(mut self, preview: bool) -> Self {
        self.preview = preview;
        self
    }

    /// Shown when the pointer rests on the tab, such as the file's path.
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// Shows the hover state without a pointer, for mocks.
    pub fn hovered(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    /// Shows the pointer on the x, for mocks.
    pub fn close_hovered(mut self, close_hovered: bool) -> Self {
        self.close_hovered = close_hovered;
        self.hovered |= close_hovered;
        self
    }
}

impl Kept {
    /// Moves the room to `at`, or takes it away, and lets the room it leaves close.
    fn land(&mut self, at: Option<usize>, width: Pixels) {
        if self.landing.map(|room| room.at) == at {
            return;
        }
        self.closing = self.landing.take();
        self.rooms += 1;
        self.landing = at.map(|at| Room {
            at,
            width,
            id: self.rooms,
            opens: true,
        });
    }

    /// Where a tab dragged to `x` in the window lands among the tabs the row shows: before the
    /// first one whose middle is past it.
    fn landing_at(&self, x: Pixels) -> usize {
        let offset = self.scroll.offset().x;
        let tabs = self
            .children
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.is_some());
        for (place, (child, _)) in tabs.enumerate() {
            // A child's bounds are where it would be unscrolled.
            if let Some(bounds) = self.scroll.bounds_for_item(child)
                && x < bounds.center().x + offset
            {
                return place;
            }
        }
        self.children.iter().flatten().count()
    }

    /// Scrolls the row a step toward the fade the pointer rests in while it drags a tab, and moves
    /// the room under it. False once there's nowhere to scroll.
    fn scroll_under_pointer(&mut self, window: &Window) -> bool {
        let Some(pointer) = self.pointer else {
            return false;
        };
        let rem = window.rem_size();
        let (row, fade) = (self.scroll.bounds(), FADE.to_pixels(rem));
        let step = SCROLL_STEP.to_pixels(rem);
        let mut offset = self.scroll.offset();
        let scrolled = if pointer.x < row.left() + fade {
            (offset.x + step).min(Pixels::ZERO)
        } else if pointer.x > row.right() - fade {
            (offset.x - step).max(-self.scroll.max_offset().x)
        } else {
            offset.x
        };
        if scrolled == offset.x {
            return false;
        }
        offset.x = scrolled;
        self.scroll.set_offset(offset);
        let width = self.landing.map_or(Pixels::ZERO, |room| room.width);
        self.land(Some(self.landing_at(pointer.x)), width);
        true
    }

    fn end_drag(&mut self) {
        self.landing = None;
        self.closing = None;
        self.pointer = None;
    }
}

impl RenderOnce for TabBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let kept = window.use_keyed_state(child_id(&self.id, "kept"), cx, |_, _| Kept {
            scroll: ScrollHandle::new(),
            shown: None,
            hovered: None,
            landing: None,
            closing: None,
            rooms: 0,
            pointer: None,
            children: Vec::new(),
        });
        let dragging = cx.has_active_drag();
        let (scroll, hovered, landing, closing) = kept.update(cx, |kept, _| {
            if !dragging {
                kept.end_drag();
            }
            if kept.shown != self.selected {
                let shown = match self.selected {
                    Some(selected) => reveal(&kept.scroll, selected, window),
                    None => true,
                };
                if shown {
                    kept.shown = self.selected;
                } else {
                    window.request_animation_frame();
                }
            }
            if kept.scroll_under_pointer(window) {
                window.request_animation_frame();
            }
            (
                kept.scroll.clone(),
                kept.hovered,
                kept.landing,
                kept.closing,
            )
        });
        let rem = window.rem_size();
        let landing = match self.landing {
            Some((at, width)) => Some(Room {
                at,
                width: width.to_pixels(rem),
                id: 0,
                opens: false,
            }),
            None => landing,
        };
        let closing = closing.filter(|closing| Some(closing.at) != landing.map(|room| room.at));
        let background = cx.theme().colors.surface_app;
        let fades = canvas(|_, _, _| {}, {
            let scroll = scroll.clone();
            move |bounds, (), window, _| {
                let (offset, max) = (-scroll.offset().x, scroll.max_offset().x);
                if offset > Pixels::ZERO {
                    paint_fade(bounds, Edge::Start, background, window);
                }
                if offset < max {
                    paint_fade(bounds, Edge::End, background, window);
                }
            }
        })
        .absolute()
        .inset_0();
        let handlers = Handlers {
            shift_closes: self.shift_closes,
            on_select: self.on_select,
            on_close: self.on_close,
            on_keep: self.on_keep,
            on_menu: self.on_menu,
        };
        let draggable = self.on_drop.is_some();
        let mut row = Vec::new();
        let mut children = Vec::new();
        let rooms = |place: usize, row: &mut Vec<AnyElement>, children: &mut Vec<_>| {
            for (room, closes) in [(closing, true), (landing, false)] {
                if let Some(room) = room.filter(|room| room.at == place) {
                    row.push(render_room(&self.id, room, closes, rem));
                    children.push(None);
                }
            }
        };
        let repeats: Vec<usize> = (0..self.tabs.len())
            .map(|index| {
                let label = &self.tabs[index].label;
                self.tabs[..index]
                    .iter()
                    .filter(|it| it.label == *label)
                    .count()
            })
            .collect();
        let shown =
            (self.tabs.into_iter().enumerate()).filter(|(index, _)| Some(*index) != self.held);
        for (place, (index, tab)) in shown.enumerate() {
            rooms(place, &mut row, &mut children);
            let hovered = tab.hovered || hovered == Some(index);
            let id = child_id(&self.id, format!("tab-{index}"));
            let selected = match self.selected == Some(index) {
                false => Selected::No,
                true if self.quiet => Selected::Outlined,
                true => Selected::Filled,
            };
            let width = scroll
                .bounds_for_item(row.len())
                .map_or(Pixels::ZERO, |bounds| bounds.size.width);
            let dragged = DraggedTab { width };
            let lifted = tab.clone();
            let repeat = repeats[index];
            let element = render_tab(id, tab, index, repeat, selected, hovered, &handlers, cx)
                .on_hover({
                    let kept = kept.clone();
                    move |&entered, _, cx| {
                        kept.update(cx, |kept, cx| {
                            if entered {
                                kept.hovered = Some(index);
                            } else if kept.hovered == Some(index) {
                                kept.hovered = None;
                            }
                            cx.notify();
                        })
                    }
                })
                .when(draggable, |element| {
                    let (kept, on_lift) = (kept.clone(), self.on_lift.clone());
                    element.on_drag(dragged, move |dragged, _, window, cx| {
                        if let Some(on_lift) = &on_lift {
                            on_lift(index, window, cx);
                        }
                        kept.update(cx, |kept, _| {
                            kept.closing = None;
                            kept.rooms += 1;
                            kept.landing = Some(Room {
                                at: index,
                                width: dragged.width,
                                id: kept.rooms,
                                opens: false,
                            });
                        });
                        let lifted = lifted.clone();
                        cx.new(|_| Lifted(lifted))
                    })
                });
            row.push(element.into_any_element());
            children.push(Some(index));
        }
        let place = children.iter().flatten().count();
        rooms(place, &mut row, &mut children);
        kept.update(cx, |kept, _| kept.children = children);
        let colors = &cx.theme().colors;
        let density = cx.density();

        let debug_id = self.id.clone();
        div()
            .id(self.id.clone())
            .debug_selector(move || format!("tab-bar-{debug_id}"))
            .flex()
            .items_center()
            .h(density.row_height + dp(8.))
            .border_b_1()
            .border_color(colors.border_subtle)
            .bg(background)
            .typeset(density.small)
            .child(
                div()
                    .id(child_id(&self.id, "row"))
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .id(child_id(&self.id, "tabs"))
                            .flex()
                            .items_center()
                            .gap(GAP)
                            .h_full()
                            .px(dp(6.))
                            .overflow_x_scroll()
                            .track_scroll(&scroll)
                            .children(row),
                    )
                    .child(fades)
                    .when_some(self.on_drop, |row, on_drop| {
                        let (moved, dropped) = (kept.clone(), kept.clone());
                        row.on_drag_move::<DraggedTab>(move |event, _, cx| {
                            let width = event.drag(cx).width;
                            let pointer = event.event.position;
                            let over = event.bounds.contains(&pointer).then_some(pointer);
                            moved.update(cx, |kept, cx| {
                                let at = over.map(|pointer| kept.landing_at(pointer.x));
                                kept.land(at, width);
                                kept.pointer = over;
                                cx.notify();
                            });
                        })
                        .on_drop::<DraggedTab>(move |_, window, cx| {
                            if let Some(room) = dropped.read(cx).landing {
                                on_drop(room.at, window, cx);
                            }
                        })
                    }),
            )
            .children(self.trailing.map(|trailing| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .pl_2()
                    .pr_2()
                    .child(trailing)
            }))
    }
}

/// Scrolls the row so the tab at `index` is clear of the fades at its edges. False when the row
/// or the tab hasn't been laid out yet, which takes a frame.
fn reveal(scroll: &ScrollHandle, index: usize, window: &Window) -> bool {
    let row = scroll.bounds();
    let Some(tab) = scroll.bounds_for_item(index).filter(|_| !row.is_empty()) else {
        return false;
    };
    let fade = FADE.to_pixels(window.rem_size());
    let mut offset = scroll.offset();
    // A tab's bounds are where it would be unscrolled.
    if tab.left() + offset.x < row.left() + fade {
        offset.x = row.left() + fade - tab.left();
    } else if tab.right() + offset.x > row.right() - fade {
        offset.x = row.right() - fade - tab.right();
    }
    scroll.set_offset(offset);
    true
}

/// The space a row makes for a dragged tab, opening, or closing once it's `closes`. It takes the
/// row's gap as well as the tab's width, as the tab would.
fn render_room(id: &ElementId, room: Room, closes: bool, rem: Pixels) -> AnyElement {
    let gap = GAP.to_pixels(rem);
    let full = room.width + gap;
    let space = div().flex_none().h_full().ml(-gap);
    if !room.opens {
        return space.w(full).into_any_element();
    }
    space
        .with_animation(
            child_id(id, format!("room-{}", room.id)),
            Animation::new(ROOM).with_easing(ease_out_quint()),
            move |space, delta| space.w(full * if closes { 1. - delta } else { delta }),
        )
        .into_any_element()
}

/// What follows the pointer while a tab is dragged.
struct Lifted(Tab);

impl Render for Lifted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        LiftedTab(self.0.clone())
    }
}

/// A tab picked up off its row, raised above the window.
#[derive(IntoElement)]
struct LiftedTab(Tab);

impl RenderOnce for LiftedTab {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let tab = render_tab(
            "lifted".into(),
            self.0,
            0,
            0,
            Selected::Lifted,
            false,
            &Handlers::default(),
            cx,
        );
        div().flex().typeset(cx.density().small).child(tab)
    }
}

/// The bar's callbacks, shared by its tabs.
#[derive(Default)]
struct Handlers {
    shift_closes: bool,
    on_select: Option<Callback<usize>>,
    on_close: Option<Callback<usize>>,
    on_keep: Option<Callback<usize>>,
    on_menu: Option<Callback<(usize, Point<Pixels>)>>,
}

/// How a tab shows that it's the selected one, or picked up.
#[derive(Clone, Copy, PartialEq)]
enum Selected {
    No,
    Filled,
    Outlined,
    Lifted,
}

/// What a test calls a selected tab: shown in the half used last, or in the other half.
fn shown_as(selected: Selected) -> Option<&'static str> {
    match selected {
        Selected::Filled => Some("tab-shown"),
        Selected::Outlined => Some("tab-quiet"),
        Selected::No | Selected::Lifted => None,
    }
}

/// How tests find a tab: by its label, numbered from the second tab with that label on, as
/// `zsh 2`.
fn named(label: &str, repeat: usize) -> String {
    match repeat {
        0 => label.to_owned(),
        repeat => format!("{label} {}", repeat + 1),
    }
}

/// The tab at `index`, which `repeat` tabs before it share a label with.
#[expect(clippy::too_many_arguments, reason = "each is one prop of the one tab")]
fn render_tab(
    id: ElementId,
    tab: Tab,
    index: usize,
    repeat: usize,
    selected: Selected,
    hovered: bool,
    handlers: &Handlers,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let theme = cx.theme();
    let colors = &theme.colors;
    let density = cx.density();
    let outlined = matches!(selected, Selected::Outlined | Selected::Lifted);
    let lifted = selected == Selected::Lifted;
    let (background, text, faint): (ColorRole, _, _) = if lifted {
        (
            |colors| colors.surface_raised,
            colors.text_strong,
            colors.text_muted,
        )
    } else if selected == Selected::Filled {
        (
            |colors| colors.surface_selected,
            colors.text_strong,
            colors.text_muted,
        )
    } else if outlined && !hovered {
        (|colors| colors.surface_app, colors.text, colors.text_muted)
    } else if hovered {
        (
            |colors| colors.surface_raised,
            colors.text,
            colors.text_faint,
        )
    } else {
        (
            |colors| colors.surface_app,
            colors.text_muted,
            colors.text_faint,
        )
    };
    let shown = selected;
    let selected = selected != Selected::No;
    let shows_close = hovered || (selected && !tab.unsaved);
    let close = div()
        .id(child_id(&id, "close"))
        .when(!lifted, |close| {
            close.debug_selector(|| format!("close-tab:{}", named(&tab.label, repeat)))
        })
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(ListRow::mark(density) + dp(3.))
        .rounded(density.radius_sm)
        .map(|close| {
            if shows_close {
                close
                    .when(tab.close_hovered, |close| close.bg(colors.border))
                    .hover(|close| close.bg(colors.border))
                    .child(Icon::new(IconName::X).size(IconSize::Small).color(text))
            } else if tab.unsaved {
                close.child(div().size(dp(7.)).rounded_full().bg(colors.text_muted))
            } else {
                close
            }
        })
        .on_click_callback(
            handlers
                .on_close
                .clone()
                .map(|on_close| callback(move |window, cx| on_close(index, window, cx))),
        );

    div()
        .id(id)
        .when(!lifted, |root| {
            root.debug_selector(|| format!("tab:{}", named(&tab.label, repeat)))
        })
        // A press on a tab leaves the keyboard focus where it was, so what the click does decides
        // where it goes.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .flex()
        .flex_none()
        .items_center()
        .gap(dp(7.))
        .max_w(dp(200.))
        .h(density.row_height - dp(4.))
        .map(|tab| match outlined {
            // The outline takes the place of a point of padding, so the tab keeps its width.
            true => tab
                .pl(dp(8.))
                .pr(dp(3.))
                .border_1()
                .border_color(colors.border),
            false => tab.pl(dp(9.)).pr(dp(4.)),
        })
        .when(lifted, |tab| tab.shadow(Shadow::Medium.layers(cx)))
        .rounded(density.radius_md)
        .bg(background(colors))
        .text_color(text)
        .children(tab.leading.map(|leading| leading()))
        .child(
            div()
                .when_some(shown_as(shown), |label, state| {
                    label.debug_selector(|| format!("{state}:{}", named(&tab.label, repeat)))
                })
                .min_w_0()
                .when(tab.preview, |label| label.italic())
                .when_some(tab.label_color, |label, color| {
                    label.text_color(color(colors))
                })
                .child(FadeText::new(tab.label).background(background)),
        )
        .children(tab.detail.map(|detail| {
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_color(faint)
                .when(detail.code, |sha| {
                    sha.font_family(theme.fonts.code.clone())
                        .typeset(density.label)
                        .when(selected, |sha| sha.text_color(text))
                })
                .child(detail.text)
        }))
        .child(close)
        .when_some(tab.tooltip.filter(|_| !lifted), |tab, tooltip| {
            tab.tooltip(text_tooltip(tooltip))
        })
        .on_click({
            let shift_closes = handlers.shift_closes;
            let (on_select, on_close, on_keep) = (
                handlers.on_select.clone(),
                handlers.on_close.clone(),
                handlers.on_keep.clone(),
            );
            move |event, window, cx| {
                cx.stop_propagation();
                let handler = if shift_closes && event.modifiers().shift {
                    &on_close
                } else if event.click_count() == 2 {
                    &on_keep
                } else {
                    &on_select
                };
                if let Some(handler) = handler {
                    handler(index, window, cx)
                }
            }
        })
        .when_some(handlers.on_close.clone(), |tab, on_close| {
            tab.on_aux_click(move |event, window, cx| {
                if event.is_middle_click() {
                    cx.stop_propagation();
                    on_close(index, window, cx)
                }
            })
        })
        .when_some(handlers.on_menu.clone(), |tab, on_menu| {
            tab.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                on_menu((index, event.position), window, cx)
            })
        })
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use gpui::AnyElement;
    use theme::DensityPreset;

    use crate::{DiffStat, FileIcon, SegmentedControl};

    fn file(name: &'static str) -> Tab {
        Tab::new(name).leading(FileIcon::file(name))
    }

    fn icon(name: IconName) -> Icon {
        Icon::new(name).size(IconSize::Medium)
    }

    /// The tab, alone in a bar sized to it, with an outline so its edges show.
    fn alone(tab: Tab, selected: bool) -> AnyElement {
        framed(
            dp(220.),
            TabBar::new("bar", [tab]).selected(selected.then_some(0)),
        )
    }

    /// The tab, selected in the half of a split not used last.
    fn quiet(tab: Tab) -> AnyElement {
        framed(
            dp(220.),
            TabBar::new("bar", [tab]).selected(Some(0)).quiet(true),
        )
    }

    #[derive(IntoElement)]
    struct Framed(theme::Dp, TabBar);

    impl RenderOnce for Framed {
        fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
            div()
                .w(self.0)
                .border_1()
                .border_color(cx.theme().colors.border)
                .child(self.1)
        }
    }

    fn framed(width: theme::Dp, bar: TabBar) -> AnyElement {
        Framed(width, bar).into_any_element()
    }

    fn row(count: usize) -> Vec<Tab> {
        const NAMES: [&str; 14] = [
            "main_view.rs",
            "mod.rs",
            "Cargo.toml",
            "tab_bar.rs",
            "README.md",
            "density.rs",
            "colors.rs",
            "list_row.rs",
            "fade_text.rs",
            "lib.rs",
            "settings.rs",
            "saving.rs",
            "documents.rs",
            "app.css",
        ];
        NAMES[..count].iter().map(|&name| file(name)).collect()
    }

    fn controls() -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(DiffStat::new(12, 3))
            .child(SegmentedControl::icons(
                "mode",
                [
                    IconName::FoldVertical,
                    IconName::FileDiff,
                    IconName::FileText,
                ],
                0,
            ))
    }

    fn gallery() -> AnyElement {
        let wide = dp(728.);
        crate::Gallery::new("TabBar")
            .section(
                "States",
                [
                    ("Resting", alone(file("mod.rs"), false)),
                    ("Hovered", alone(file("mod.rs").hovered(true), false)),
                    ("Selected", alone(file("mod.rs"), true)),
                    (
                        "Selected, pointer on x",
                        alone(file("mod.rs").close_hovered(true), true),
                    ),
                    ("Selected in the other half", quiet(file("mod.rs"))),
                    (
                        "In the other half, hovered",
                        quiet(file("mod.rs").hovered(true)),
                    ),
                    ("Unsaved", alone(file("mod.rs").unsaved(true), false)),
                    (
                        "Unsaved, hovered",
                        alone(file("mod.rs").unsaved(true).hovered(true), false),
                    ),
                    (
                        "Conflicted",
                        alone(
                            file("mod.rs").label_color(|colors| colors.diff_removed),
                            false,
                        ),
                    ),
                    ("From a commit", alone(file("mod.rs").sha("4e1a9c2"), false)),
                    ("Preview", alone(file("mod.rs").preview(true), false)),
                    (
                        "A long name",
                        alone(file("a_rather_long_file_name_for_a_tab.rs"), false),
                    ),
                    (
                        "Terminal",
                        alone(
                            Tab::new("Terminal").leading(icon(IconName::FileTerminal)),
                            false,
                        ),
                    ),
                    (
                        "Log viewer",
                        alone(Tab::new("Log").leading(icon(IconName::ScrollText)), false),
                    ),
                ],
            )
            .section(
                "Two files of one name",
                [(
                    "Each shows its folder",
                    framed(
                        dp(360.),
                        TabBar::new(
                            "bar",
                            [
                                file("mod.rs").detail("project"),
                                file("mod.rs").detail("palette"),
                            ],
                        )
                        .selected(Some(0)),
                    ),
                )],
            )
            .section(
                "A row",
                [
                    (
                        "One tab",
                        framed(wide, TabBar::new("one", row(1)).selected(Some(0))),
                    ),
                    (
                        "Four tabs",
                        framed(wide, TabBar::new("four", row(4)).selected(Some(1))),
                    ),
                    (
                        "Fourteen, faded where more are past the edge",
                        framed(wide, TabBar::new("many", row(14)).selected(Some(2))),
                    ),
                    (
                        "Scrolled to a selected tab in the middle",
                        framed(wide, TabBar::new("scrolled", row(14)).selected(Some(8))),
                    ),
                    (
                        "With the file's controls at its end",
                        framed(
                            wide,
                            TabBar::new("controls", row(4))
                                .selected(Some(0))
                                .trailing(controls()),
                        ),
                    ),
                ],
            )
            .section(
                "Dragging",
                [
                    (
                        "Picked up, under the pointer",
                        div()
                            .p_2()
                            .child(LiftedTab(file("tab_bar.rs")))
                            .into_any_element(),
                    ),
                    (
                        "Its own row, with room where it will land",
                        framed(
                            wide,
                            TabBar::new("held", row(5))
                                .selected(Some(0))
                                .held(Some(3))
                                .landing(Some((1, dp(104.)))),
                        ),
                    ),
                    (
                        "The other half's row, with room for it",
                        framed(
                            wide,
                            TabBar::new("room", row(3))
                                .selected(Some(0))
                                .quiet(true)
                                .landing(Some((2, dp(104.)))),
                        ),
                    ),
                ],
            )
            .into_any_element()
    }

    vec![
        mock::Mock::component("tab_bar", "gallery", gallery).size(800., 1420.),
        mock::Mock::new("tab_bar", "dense", |_, cx| {
            cx.set_global(DensityPreset::Dense.density());
            mock::element_view(cx, gallery)
        })
        .size(800., 1420.),
    ]
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests click at window pixels")]
mod tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{
        Context, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext,
        VisualTestContext, point, px,
    };

    use super::*;

    #[derive(Debug, PartialEq)]
    enum Event {
        Select(usize),
        Close(usize),
        Keep(usize),
        Menu(usize),
        /// The bar a tab was picked up from, and its index there.
        Lift(&'static str, usize),
        /// The bar a tab was dropped on, and where it landed.
        Drop(&'static str, usize),
    }

    struct Bar {
        events: Rc<RefCell<Vec<Event>>>,
        shift_closes: bool,
        held: Option<usize>,
    }

    impl Render for Bar {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let log = |event: fn(usize) -> Event| {
                let events = self.events.clone();
                move |index, _: &mut Window, _: &mut App| events.borrow_mut().push(event(index))
            };
            let events = self.events.clone();
            let dropped = |bar: &'static str| {
                let events = self.events.clone();
                move |at, _: &mut Window, _: &mut App| {
                    events.borrow_mut().push(Event::Drop(bar, at))
                }
            };
            let lifted = {
                let (events, this) = (self.events.clone(), cx.entity().downgrade());
                move |index, _: &mut Window, cx: &mut App| {
                    events.borrow_mut().push(Event::Lift("bar", index));
                    this.update(cx, |bar, cx| {
                        bar.held = Some(index);
                        cx.notify();
                    })
                    .ok();
                }
            };
            div()
                .w(px(800.))
                .child(TabBar::new("other", [Tab::new("three")]).on_drop(dropped("other")))
                .child(
                    TabBar::new("bar", [Tab::new("one"), Tab::new("two")])
                        .selected(Some(0))
                        .shift_closes(self.shift_closes)
                        .on_select(log(Event::Select))
                        .on_close(log(Event::Close))
                        .on_keep(log(Event::Keep))
                        .on_menu(move |(index, _), _, _| {
                            events.borrow_mut().push(Event::Menu(index))
                        })
                        .held(self.held)
                        .on_lift(lifted)
                        .on_drop(dropped("bar")),
                )
        }
    }

    /// The events a bar of two tabs reported, the bar's window, and the middle of its second tab.
    fn bar(
        cx: &mut TestAppContext,
        shift_closes: bool,
    ) -> (
        Rc<RefCell<Vec<Event>>>,
        &mut VisualTestContext,
        Point<Pixels>,
    ) {
        cx.update(theme::init);
        let events = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, _| Bar {
            events: events.clone(),
            shift_closes,
            held: None,
        });
        let second = cx
            .debug_bounds("tab:two")
            .expect("the tab is drawn")
            .center();
        (events, cx, second)
    }

    #[gpui::test]
    fn a_click_selects_and_a_double_click_keeps(cx: &mut TestAppContext) {
        let (events, cx, second) = bar(cx, true);
        cx.simulate_click(second, Modifiers::none());
        cx.simulate_event(MouseDownEvent {
            position: second,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 2,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: second,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 2,
        });
        assert_eq!(*events.borrow(), [Event::Select(1), Event::Keep(1)]);
    }

    #[gpui::test]
    fn the_x_closes_without_selecting(cx: &mut TestAppContext) {
        let (events, cx, _) = bar(cx, true);
        let close = cx.debug_bounds("close-tab:one").expect("the x is drawn");
        cx.simulate_click(close.center(), Modifiers::none());
        assert_eq!(*events.borrow(), [Event::Close(0)]);
    }

    #[gpui::test]
    fn middle_and_shift_clicks_close(cx: &mut TestAppContext) {
        let (events, cx, second) = bar(cx, true);
        cx.simulate_mouse_down(second, MouseButton::Middle, Modifiers::none());
        cx.simulate_mouse_up(second, MouseButton::Middle, Modifiers::none());
        cx.simulate_click(second, Modifiers::shift());
        assert_eq!(*events.borrow(), [Event::Close(1), Event::Close(1)]);
    }

    #[gpui::test]
    fn shift_click_selects_when_turned_off(cx: &mut TestAppContext) {
        let (events, cx, second) = bar(cx, false);
        cx.simulate_click(second, Modifiers::shift());
        assert_eq!(*events.borrow(), [Event::Select(1)]);
    }

    /// Presses the tab at `from`, drags it through `to`, and lets go there.
    fn drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(
            from + point(px(5.), px(0.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    }

    #[gpui::test]
    fn a_tab_drags_past_the_middle_of_the_next(cx: &mut TestAppContext) {
        let (events, cx, second) = bar(cx, true);
        let first = cx
            .debug_bounds("tab:one")
            .expect("the tab is drawn")
            .center();
        let past = cx
            .debug_bounds("tab:two")
            .expect("the tab is drawn")
            .right();
        drag(cx, first, point(past - px(4.), second.y));
        assert_eq!(
            *events.borrow(),
            [Event::Lift("bar", 0), Event::Drop("bar", 1)]
        );
    }

    #[gpui::test]
    fn a_tab_dropped_where_it_was_lands_there(cx: &mut TestAppContext) {
        let (events, cx, _) = bar(cx, true);
        let first = cx
            .debug_bounds("tab:one")
            .expect("the tab is drawn")
            .center();
        drag(cx, first, first + point(px(4.), px(0.)));
        assert_eq!(
            *events.borrow(),
            [Event::Lift("bar", 0), Event::Drop("bar", 0)]
        );
    }

    #[gpui::test]
    fn a_tab_drags_into_another_bar(cx: &mut TestAppContext) {
        let (events, cx, second) = bar(cx, true);
        let other = cx.debug_bounds("tab-bar-other").expect("the bar is drawn");
        drag(cx, second, point(other.right() - px(40.), other.center().y));
        assert_eq!(
            *events.borrow(),
            [Event::Lift("bar", 1), Event::Drop("other", 1)]
        );
    }

    #[gpui::test]
    fn a_right_click_opens_the_menu(cx: &mut TestAppContext) {
        let (events, cx, second) = bar(cx, true);
        cx.simulate_mouse_down(second, MouseButton::Right, Modifiers::none());
        assert_eq!(*events.borrow(), [Event::Menu(1)]);
    }
}
