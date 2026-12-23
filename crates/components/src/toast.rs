//! A notice in the window's corner, outlined in its tone, with a line along its bottom that
//! drains until it folds away.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, ElementId, Hsla, SharedString, Window, div, prelude::*, relative,
};
use theme::{ActiveTheme, Dp, HAIRLINE, IconSize, Shadow, Typeset, dp};
use web_time::Instant;

use crate::{
    Animate, Button, ButtonStyle, Callback, IconButton, IconName, Tag, Tone, callback, child_id,
};

/// Wide enough for a path in its detail before it wraps.
const WIDTH: Dp = dp(340.);

#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    tone: Tone,
    title: SharedString,
    tag: Option<Tag>,
    /// The second line, and whether it's in the code font.
    detail: Option<(SharedString, bool)>,
    timer: Option<Timer>,
    action: Option<(SharedString, Callback<()>)>,
    on_close: Option<Callback<()>>,
    on_hover: Option<Callback<bool>>,
}

impl Toast {
    pub fn new(id: impl Into<ElementId>, tone: Tone, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            tone,
            title: title.into(),
            tag: None,
            detail: None,
            timer: None,
            action: None,
            on_close: None,
            on_hover: None,
        }
    }

    /// Follows the title, such as where a failure came from.
    pub fn tag(mut self, tag: Tag) -> Self {
        self.tag = Some(tag);
        self
    }

    /// A second line in the code font, such as the error's message.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some((detail.into(), true));
        self
    }

    /// A second line in the interface's font, such as what happens next.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.detail = Some((note.into(), false));
        self
    }

    /// The line along the bottom: how much of `total` is `left`. While the time runs, `left` is
    /// what was left when it started running `since`, a time from the executor's clock, and the
    /// line runs down from there.
    pub fn timer(mut self, total: Duration, left: Duration, since: Option<Instant>) -> Self {
        self.timer = Some(Timer { total, left, since });
        self
    }

    /// A button before the x, such as Undo.
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), callback(handler)));
        self
    }

    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(callback(handler));
        self
    }

    pub fn on_hover(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(std::rc::Rc::new(handler));
        self
    }
}

impl RenderOnce for Toast {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let density = cx.density();
        let hue = (self.tone.mark(colors)).map_or(colors.text_faint, |(_, hue)| hue);
        // Inset by the corner radius, so the line stays clear of the rounded corners.
        let line = self.timer.map(|timer| {
            div()
                .absolute()
                .bottom_0()
                .left(density.radius_lg)
                .right(density.radius_lg)
                .h(HAIRLINE)
                .child(timer.line(child_id(&self.id, "timer"), hue))
        });
        div()
            .id(self.id)
            .debug_selector(|| "toast".into())
            .relative()
            .flex()
            .gap_2p5()
            .w(WIDTH)
            .py_2p5()
            .pl_3()
            .pr_2p5()
            .overflow_hidden()
            .rounded(density.radius_lg)
            .border_1()
            .border_color(self.tone.outline(colors))
            .bg(colors.surface_raised)
            .shadow(Shadow::Medium.layers(cx))
            .children(
                self.tone
                    .icon(IconSize::Large, colors)
                    .map(|icon| div().mt_0p5().child(icon)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .typeset(density.body)
                            .text_color(colors.text_strong)
                            .child({
                                let title = self.title;
                                div()
                                    .debug_selector(|| format!("toast:{title}"))
                                    .child(title)
                            })
                            .children(self.tag),
                    )
                    .children(self.detail.map(|(detail, code)| {
                        div()
                            .when(code, |line| line.font_family(theme.fonts.code.clone()))
                            .typeset(density.small)
                            .text_color(colors.text_muted)
                            .child(detail)
                    })),
            )
            .child(
                div()
                    .self_start()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .children(self.action.map(|(label, handler)| {
                        let selector = format!("toast-{}", label.to_lowercase());
                        div().debug_selector(|| selector).child(
                            Button::new("action", label)
                                .style(ButtonStyle::Outline)
                                .small()
                                .on_click(move |window, cx| handler((), window, cx)),
                        )
                    }))
                    .child(
                        div().debug_selector(|| "toast-close".into()).child(
                            IconButton::new("close", IconName::X)
                                .size(dp(20.))
                                .on_raised()
                                .color(|colors| colors.text_faint)
                                .when_some(self.on_close, |button, handler| {
                                    button.on_click(move |window, cx| handler((), window, cx))
                                }),
                        ),
                    ),
            )
            .children(line)
            .when_some(self.on_hover, |toast, handler| {
                toast.on_hover(move |hovered, window, cx| handler(*hovered, window, cx))
            })
    }
}

/// How much of a toast's time is left, and since when it runs.
struct Timer {
    total: Duration,
    left: Duration,
    since: Option<Instant>,
}

impl Timer {
    /// The part of the line for the time left. It runs down with motion reduced too, since it
    /// tells the reader how long the toast stays.
    fn line(&self, id: ElementId, hue: Hsla) -> AnyElement {
        let left = self.left.as_secs_f32() / self.total.as_secs_f32().max(f32::EPSILON);
        let left = left.min(1.);
        let line = div()
            .debug_selector(|| "toast-timer".into())
            .h_full()
            .bg(hue)
            .w(relative(left));
        let Some(since) = self.since else {
            return line.into_any_element();
        };
        line.animate(id, Animation::new(self.left), move |line, ran| {
            line.w(relative(left * (1. - ran)))
        })
        .starting_at(since)
        .ignoring_reduced_motion()
        .into_any_element()
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("toast", "gallery", || {
            crate::Gallery::new("Toast")
                .section(
                    "Tones",
                    [
                        (
                            "Error, half its time left",
                            Toast::new("error", Tone::Error, "Couldn't read changes")
                                .tag(Tag::new("Fixture").accent())
                                .detail(
                                    "~/code/harbor-wt/tooltip-clip is not in a sample repository",
                                )
                                .timer(Duration::from_secs(20), Duration::from_secs(11), None)
                                .into_any_element(),
                        ),
                        (
                            "Neutral, with an action",
                            Toast::new("action", Tone::Neutral, "Closed cargo test")
                                .note("Its shell stops in 8 seconds")
                                .action("Undo", |_, _| {})
                                .timer(Duration::from_secs(20), Duration::from_secs(12), None)
                                .into_any_element(),
                        ),
                        (
                            "Success",
                            Toast::new("success", Tone::Success, "Cloned harbor")
                                .tag(Tag::new("Git"))
                                .detail("~/code/harbor")
                                .into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(960., 360.),
    ]
}
