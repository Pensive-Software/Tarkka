//! A notice in the window's corner, outlined in its tone, with a line along its bottom that
//! drains until it folds away.

use std::{sync::Arc, time::Duration};

use gpui::{
    Animation, AnyElement, App, Div, ElementId, FontFeatures, Hsla, SharedString, Window, div,
    prelude::*, relative,
};
use theme::{ActiveTheme, Dp, HAIRLINE, IconSize, Shadow, Typeset, dp};
use web_time::Instant;

use crate::{
    Animate, Button, ButtonStyle, Callback, CopyButton, Fix, IconButton, IconName, Spinner, Tag,
    Tone, callback, child_id, error_text::ErrorText, outcome::outline,
};

/// Wide enough for a path in its detail before it wraps.
const WIDTH: Dp = dp(340.);

#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    tone: Tone,
    working: bool,
    title: SharedString,
    tag: Option<Tag>,
    detail: Option<AnyElement>,
    fixes: Vec<Fix>,
    timer: Option<Timer>,
    action: Option<(SharedString, Callback<()>)>,
    copied: Option<SharedString>,
    on_close: Option<Callback<()>>,
    on_hover: Option<Callback<bool>>,
}

impl Toast {
    pub fn new(id: impl Into<ElementId>, tone: Tone, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            tone,
            working: false,
            title: title.into(),
            tag: None,
            detail: None,
            fixes: Vec::new(),
            timer: None,
            action: None,
            copied: None,
            on_close: None,
            on_hover: None,
        }
    }

    /// Spins in place of the tone's icon, and can't be closed. The outline eases into the tone that
    /// comes after.
    pub fn working(mut self, working: bool) -> Self {
        self.working = working;
        self
    }

    /// Follows the title, such as where a failure came from.
    pub fn tag(mut self, tag: Tag) -> Self {
        self.tag = Some(tag);
        self
    }

    /// A second line in the code font, such as the error's message.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(ErrorText(detail.into()).into_any_element());
        self
    }

    /// A second line in the interface's font, such as what happens next.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.detail = Some(note_line(note.into()).into_any_element());
        self
    }

    /// A [`Self::note`] with a number that counts down. Its digits all take the same width, so the
    /// text after them doesn't shift.
    pub fn counting_note(mut self, note: impl Into<SharedString>) -> Self {
        let even_digits = FontFeatures(Arc::new(vec![("tnum".into(), 1)]));
        let line = note_line(note.into()).font_features(even_digits);
        self.detail = Some(line.into_any_element());
        self
    }

    /// Ways to fix the problem, under the second line.
    pub fn fixes(mut self, fixes: impl IntoIterator<Item = Fix>) -> Self {
        self.fixes = fixes.into_iter().collect();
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

    /// A button before the x that copies `text`.
    pub fn copies(mut self, text: impl Into<SharedString>) -> Self {
        self.copied = Some(text.into());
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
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
        let buttons = div()
            // A button taller than the title doesn't push the detail down.
            .h(density.body.line_height)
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
            .children(self.copied.map(|text| {
                CopyButton::new("copy", text)
                    .look(|button| button.size(dp(20.)).color(|colors| colors.text_faint))
            }))
            .when(!self.working, |buttons| {
                buttons.child(
                    div().debug_selector(|| "toast-close".into()).child(
                        IconButton::new("close", IconName::X)
                            .size(dp(20.))
                            .on_raised()
                            .color(|colors| colors.text_faint)
                            .when_some(self.on_close, |button, handler| {
                                button.on_click(move |window, cx| handler((), window, cx))
                            }),
                    ),
                )
            });
        let icon = match self.working {
            true => Some(
                Spinner::new("working")
                    .size(IconSize::Large)
                    .into_any_element(),
            ),
            false => (self.tone.icon(IconSize::Large, colors)).map(IntoElement::into_any_element),
        };
        let rest = colors.border;
        let toast = div()
            .id(self.id.clone())
            .debug_selector(|| "toast".into())
            .block_mouse_except_scroll()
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
            .bg(colors.surface_raised)
            .shadow(Shadow::Medium.layers(cx))
            .children(icon.map(|icon| div().mt_0p5().child(icon)))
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
                            .gap_2p5()
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap_2()
                                    .typeset(density.body)
                                    .text_color(colors.text_strong)
                                    .child({
                                        let title = self.title;
                                        div()
                                            .debug_selector(|| format!("toast:{title}"))
                                            .min_w_0()
                                            .child(title)
                                    })
                                    .children(self.tag),
                            )
                            .child(buttons),
                    )
                    .children(self.detail.map(|detail| {
                        div()
                            .typeset(density.small)
                            .text_color(colors.text_muted)
                            .child(detail)
                    }))
                    .children(self.fixes),
            )
            .children(line)
            .when_some(self.on_hover, |toast, handler| {
                toast.on_hover(move |hovered, window, cx| handler(*hovered, window, cx))
            });
        outline(toast, &self.id, Some(rest), self.tone, window, cx)
    }
}

fn note_line(note: SharedString) -> Div {
    div()
        .debug_selector(|| format!("toast-note:{note}"))
        .child(note)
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
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
