//! The bar that steps through a list of things to read: back, what the next step does, how far
//! along it is, and the way to every key. It always shows, with the keys that do the same. Where
//! there's little room the keys go first, then most of the words, but never the way to the keys.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, Div, ElementId, Pixels, SharedString, Stateful, Window, div,
    ease_out_quint, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Density, Dp, HAIRLINE, Shadow, Typeset, dp};

use crate::{
    Animate, Callback, ClosingKbd, OnClick as _, callback, child_id,
    closing_kbd::{self, closing},
    natural_width,
    transition::transition,
};

/// Wide enough for most steps, so the bar stays still as its text changes. A longer step takes
/// what it needs, and both give way where there's no room.
const NEXT: Dp = dp(190.);
const COUNT: Dp = dp(124.);
const HELP_SHORT: Dp = dp(28.);
/// On each side of a part's text, where there's room.
const PADDING: Dp = dp(12.);

/// How long after a step is ready its border starts to show, so it's seen after what made it
/// ready, and how long it then takes.
const READY_AFTER: Duration = Duration::from_millis(140);
const READY: Duration = Duration::from_millis(320);

/// How much the bar shows, from the most to the least.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Shows {
    All,
    /// All but the key that goes back.
    NextKey,
    Words,
    /// Few words, closer together.
    Short,
    /// Those without the count.
    Steps,
}

/// One of the bar's steps: what it does and its keys, or grayed out when there's nowhere to go.
pub struct Step {
    label: SharedString,
    short: SharedString,
    keys: Option<SharedString>,
    works_while_typing: bool,
    enabled: bool,
    ready: bool,
}

impl Step {
    pub fn new(label: impl Into<SharedString>, keys: Option<SharedString>) -> Self {
        let label = label.into();
        Self {
            short: label.clone(),
            label,
            keys,
            works_while_typing: false,
            enabled: true,
            ready: false,
        }
    }

    /// What it says where there's little room.
    pub fn short(mut self, short: impl Into<SharedString>) -> Self {
        self.short = short.into();
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Whether what's here is done, so this is the step to take. A green border fades in on it.
    pub fn ready(mut self, ready: bool) -> Self {
        self.ready = ready;
        self
    }

    /// Whether its keys do the same while typing, so they stay.
    pub fn works_while_typing(mut self, works: bool) -> Self {
        self.works_while_typing = works;
        self
    }
}

#[derive(IntoElement)]
pub struct StepBar {
    id: ElementId,
    back: Step,
    next: Step,
    count: SharedString,
    short_count: SharedString,
    room: Option<Pixels>,
    typing: bool,
    help_open: bool,
    on_back: Option<Callback<()>>,
    on_next: Option<Callback<()>>,
    on_help: Option<Callback<()>>,
}

impl StepBar {
    pub fn new(
        id: impl Into<ElementId>,
        back: Step,
        next: Step,
        count: impl Into<SharedString>,
    ) -> Self {
        let count = count.into();
        Self {
            id: id.into(),
            back,
            next,
            short_count: count.clone(),
            count,
            room: None,
            typing: false,
            help_open: false,
            on_back: None,
            on_next: None,
            on_help: None,
        }
    }

    pub fn height(density: &Density) -> Dp {
        density.row_height + dp(6.)
    }

    /// How far along it is, where there's little room.
    pub fn short_count(mut self, count: impl Into<SharedString>) -> Self {
        self.short_count = count.into();
        self
    }

    /// The most room there is for it, which it shows less to fit in.
    pub fn room(mut self, room: Option<Pixels>) -> Self {
        self.room = room;
        self
    }

    /// Whether the keys type rather than step, which closes them up.
    pub fn typing(mut self, typing: bool) -> Self {
        self.typing = typing;
        self
    }

    /// Whether the list of keys its question mark opens is showing.
    pub fn help_open(mut self, open: bool) -> Self {
        self.help_open = open;
        self
    }

    pub fn on_back(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_back = Some(callback(handler));
        self
    }

    pub fn on_next(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_next = Some(callback(handler));
        self
    }

    /// Shows a question mark that opens the list of keys.
    pub fn on_help(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_help = Some(callback(handler));
        self
    }
}

impl StepBar {
    /// The bar with what it `shows`. It's `steady` when its width doesn't follow from its words.
    fn bar(&self, shows: Shows, steady: bool, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let ready_edge = self.ready_edge(window, cx);
        let next_keys = self.next.keys.clone().filter(|_| shows <= Shows::NextKey);
        let next_keys = next_keys.map_or(Pixels::ZERO, |keys| closing_kbd::room(keys, window, cx));
        let next_id = child_id(&self.id, "next-width");
        let closes = transition(&next_id, self.closes(&self.next), window, cx);
        let label = div()
            .typeset(cx.density().body)
            .child(self.next.label.clone());
        let next_needs = natural_width(label, window, cx)
            + next_keys
            + (PADDING * 2.).to_pixels(window.rem_size());
        let next_width = NEXT.to_pixels(window.rem_size()).max(next_needs);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let short = shows >= Shows::Short;
        let part = |part: &'static str| -> Stateful<Div> {
            div()
                .id(part)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .h_full()
                .when_else(short, |part| part.px_1p5(), |part| part.px(PADDING))
        };
        let clicks = |part: Stateful<Div>, handler: &Option<Callback<()>>| {
            part.hover(|part| part.bg(colors.surface_hover))
                .on_click_callback(handler.clone())
        };
        let step = |id, step: &Step, keys: bool, handler| {
            let color: ColorRole = match step.enabled {
                true => |colors| colors.text_strong,
                false => |colors| colors.text_faint,
            };
            let label = match short {
                true => step.short.clone(),
                false => step.label.clone(),
            };
            let keys = step.keys.clone().filter(|_| keys);
            let keys = keys.map(|keys| {
                ClosingKbd::new(child_id(&self.id, format!("{id}-keys")), keys)
                    .bright(step.enabled)
                    .closed(self.closes(step))
            });
            let name = step.label.clone();
            part(id)
                .debug_selector(move || format!("{id}:{name}"))
                .text_color(color(colors))
                .child(label)
                .children(keys)
                .when(step.enabled, |part| clicks(part, handler))
        };
        let line = || {
            div()
                .flex_none()
                .w(HAIRLINE)
                .h(Self::height(density) / 2.)
                .bg(colors.border)
        };
        let count = match short {
            true => self.short_count.clone(),
            false => self.count.clone(),
        };
        let radius = density.radius_lg;
        let inner = radius - dp(1.);
        let next = step("next", &self.next, shows <= Shows::NextKey, &self.on_next)
            .relative()
            .children(ready_edge);
        let next = match steady {
            true => closing(next, &next_id, closes, move |next, open| {
                next.w(next_width - next_keys * (1. - open)).flex_shrink(1.)
            }),
            false => next.into_any_element(),
        };
        div()
            .id(self.id.clone())
            .flex()
            .flex_none()
            .max_w_full()
            .items_center()
            .h(Self::height(density))
            .rounded(radius)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface_panel)
            .shadow(Shadow::Small.layers(cx))
            .typeset(density.body)
            .whitespace_nowrap()
            // The code under it doesn't take its clicks.
            .block_mouse_except_scroll()
            .child(step("back", &self.back, shows == Shows::All, &self.on_back).rounded_l(inner))
            .child(line())
            .child(next)
            .when(shows != Shows::Steps, |bar| {
                let count = part("count").text_color(colors.text).child(count);
                bar.child(line())
                    .child(count.when(steady, |count| count.w(COUNT).flex_shrink(1.)))
            })
            .when(self.on_help.is_some(), |bar| {
                let help = clicks(part("help"), &self.on_help)
                    .debug_selector(|| "step-help".into())
                    .w(if short {
                        HELP_SHORT
                    } else {
                        Self::height(density)
                    })
                    .px_0()
                    .rounded_r(inner)
                    .when(self.help_open, |help| help.bg(colors.surface_selected))
                    .text_color(colors.text)
                    .child("?");
                bar.child(line()).child(help)
            })
    }
}

impl StepBar {
    fn closes(&self, step: &Step) -> bool {
        self.typing && !step.works_while_typing
    }

    /// The green border on the next step once it's ready.
    fn ready_edge(&self, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let id = child_id(&self.id, "ready");
        let change = transition(&id, self.next.ready, window, cx);
        let edge = div()
            .absolute()
            .inset(dp(2.))
            .rounded(cx.density().radius_lg - dp(3.))
            .border_2()
            .border_color(cx.theme().colors.diff_added);
        if !change.to {
            return None;
        }
        if !change.moved() {
            return Some(edge.into_any_element());
        }
        let whole = READY_AFTER + READY;
        let waits = READY_AFTER.div_duration_f32(whole);
        let ease = ease_out_quint();
        let edge = edge.animate(
            change.animation_id(&id, "fade"),
            Animation::new(whole),
            move |edge, delta| edge.opacity(ease(((delta - waits) / (1. - waits)).max(0.))),
        );
        Some(edge.into_any_element())
    }
}

impl RenderOnce for StepBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shows = match self.room {
            None => Shows::All,
            Some(room) => [Shows::All, Shows::NextKey, Shows::Words, Shows::Short]
                .into_iter()
                .find(|shows| {
                    let bar = self.bar(*shows, false, window, cx);
                    natural_width(bar, window, cx) <= room
                })
                .unwrap_or(Shows::Steps),
        };
        self.bar(shows, shows < Shows::Short, window, cx)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
