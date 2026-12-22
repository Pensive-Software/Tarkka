//! The bar that steps through a list of things to read: back, what the next step does, how far
//! along it is, and the way to every key. It always shows, with the keys that do the same.

use gpui::{App, Div, ElementId, SharedString, Stateful, Window, div, prelude::*};
use theme::{ActiveTheme, ColorRole, Density, Dp, HAIRLINE, Shadow, Typeset, dp};

use crate::{Callback, Kbd, OnClick as _, callback};

/// Wide enough for the longest step, so the bar stays still as its text changes. Both give way
/// where there's no room.
const NEXT: Dp = dp(190.);
const COUNT: Dp = dp(124.);

/// One of the bar's steps: what it does and its keys, or grayed out when there's nowhere to go.
pub struct Step {
    label: SharedString,
    keys: Option<SharedString>,
    enabled: bool,
}

impl Step {
    pub fn new(label: impl Into<SharedString>, keys: Option<SharedString>) -> Self {
        Self {
            label: label.into(),
            keys,
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[derive(IntoElement)]
pub struct StepBar {
    id: ElementId,
    back: Step,
    next: Step,
    count: SharedString,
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
        Self {
            id: id.into(),
            back,
            next,
            count: count.into(),
            help_open: false,
            on_back: None,
            on_next: None,
            on_help: None,
        }
    }

    pub fn height(density: &Density) -> Dp {
        density.row_height + dp(6.)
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

    pub fn on_help(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_help = Some(callback(handler));
        self
    }
}

impl RenderOnce for StepBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let part = |part: &'static str| -> Stateful<Div> {
            div()
                .id(part)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap_2()
                .h_full()
                .px_3()
        };
        let clicks = |part: Stateful<Div>, handler: Option<Callback<()>>| {
            part.hover(|part| part.bg(colors.surface_selected))
                .on_click_callback(handler)
        };
        let step = |id, step: Step, handler| {
            let color: ColorRole = match step.enabled {
                true => |colors| colors.text_strong,
                false => |colors| colors.text_faint,
            };
            let label = step.label.clone();
            part(id)
                .debug_selector(move || format!("{id}:{label}"))
                .text_color(color(colors))
                .child(step.label)
                .children(step.keys.map(|keys| Kbd::new(keys).bright(step.enabled)))
                .when(step.enabled, |part| clicks(part, handler))
        };
        let line = || {
            div()
                .flex_none()
                .w(HAIRLINE)
                .h(Self::height(density) / 2.)
                .bg(colors.border_strong)
        };
        let radius = density.radius_lg;
        let inner = radius - dp(1.);
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .max_w_full()
            .items_center()
            .h(Self::height(density))
            .rounded(radius)
            .border_1()
            .border_color(colors.border_strong)
            .bg(colors.surface_panel)
            .shadow(Shadow::Small.layers(cx))
            .typeset(density.body)
            .whitespace_nowrap()
            // The code under it doesn't take its clicks.
            .occlude()
            .child(step("back", self.back, self.on_back).rounded_l(inner))
            .child(line())
            .child(
                step("next", self.next, self.on_next)
                    .w(NEXT)
                    .flex_shrink(1.),
            )
            .child(line())
            .child(
                part("count")
                    .w(COUNT)
                    .flex_shrink(1.)
                    .text_color(colors.text)
                    .child(self.count),
            )
            .child(line())
            .child(
                clicks(part("help"), self.on_help)
                    .debug_selector(|| "step-help".into())
                    .w(Self::height(density))
                    .px_0()
                    .rounded_r(inner)
                    .when(self.help_open, |help| help.bg(colors.surface_selected))
                    .text_color(colors.text)
                    .child("?"),
            )
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use gpui::AnyElement;

    fn bar(id: &'static str, back: bool, next: &'static str, on: bool, help: bool) -> AnyElement {
        let back = Step::new("Back", Some("Shift Space".into())).enabled(back);
        let next = Step::new(next, on.then(|| "Space".into())).enabled(on);
        StepBar::new(id, back, next, "4 of 23")
            .help_open(help)
            .into_any_element()
    }

    vec![
        mock::Mock::component("step_bar", "gallery", || {
            crate::Gallery::new("StepBar")
                .section(
                    "Steps",
                    [
                        (
                            "At the start",
                            bar("start", false, "Next change", true, false),
                        ),
                        ("Partway", bar("partway", true, "Next change", true, false)),
                        (
                            "In a change taller than the page",
                            bar("long", true, "118 more lines", true, false),
                        ),
                        ("At the end", bar("end", true, "Last change", false, false)),
                        (
                            "With the keys open",
                            bar("help", true, "Next change", true, true),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(1160., 340.),
    ]
}
