//! A button for an action that throws work away: the first click asks and the second acts. To
//! ask, it stretches left from its icon to fit the question, outlined and tinted red, and a click
//! anywhere else shrinks it back.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, ElementId, FontWeight, Pixels, SharedString, Window, div,
    ease_out_quint, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, IconSize, Typeset, dp, faded};

use crate::{
    Callback, Icon, IconName, OnClick as _, Spinner, Tone, callback, child_id, outcome,
    tooltip::text_tooltip,
    transition::{mix, transition},
};

/// How long the button takes to stretch to the width of a new label.
const STRETCH: Duration = Duration::from_millis(200);
/// How long its icon and fill take to turn red, or back.
const TURN: Duration = Duration::from_millis(160);
/// How long a label waits to come in, so it follows the edge out.
const LABEL_LAG: Duration = Duration::from_millis(50);
const LABEL_FADE: Duration = Duration::from_millis(110);
const LABEL_SLIDE: Duration = Duration::from_millis(160);
/// How far a label slides in from, behind the icon.
const SLIDE: Dp = dp(4.);
/// From the label to the right edge.
const END: Dp = dp(8.);
const HEIGHT: Dp = dp(24.);

/// Where the button is in its two clicks.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ConfirmState {
    /// Its icon alone. A click arms it.
    #[default]
    Idle,
    /// Asking its question. A click confirms, and a press anywhere else only disarms it.
    Armed,
    /// Doing what was confirmed, saying so, such as "Deleting…".
    Running(SharedString),
    /// How it went, for a moment: the tone's outline and mark, and what happened, such as
    /// "Aborted". A click arms it again.
    Done(Tone, SharedString),
}

#[derive(IntoElement)]
pub struct ConfirmButton {
    id: ElementId,
    icon: IconName,
    question: SharedString,
    state: ConfirmState,
    icon_color: ColorRole,
    bordered: bool,
    tooltip: Option<SharedString>,
    on_arm: Option<Callback<()>>,
    on_confirm: Option<Callback<()>>,
    on_disarm: Option<Callback<()>>,
}

impl ConfirmButton {
    /// A 24 px square with `icon` in `text_muted`, which asks `question`, such as "Delete?".
    pub fn new(
        id: impl Into<ElementId>,
        icon: IconName,
        question: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            question: question.into(),
            state: ConfirmState::Idle,
            icon_color: |colors| colors.text_muted,
            bordered: false,
            tooltip: None,
            on_arm: None,
            on_confirm: None,
            on_disarm: None,
        }
    }

    pub fn state(mut self, state: ConfirmState) -> Self {
        self.state = state;
        self
    }

    /// The icon's color role while it isn't asking. Asking turns it red.
    pub fn icon_color(mut self, color: ColorRole) -> Self {
        self.icon_color = color;
        self
    }

    /// Outlined and filled at rest like a secondary button, for a header rather than a row.
    pub fn bordered(mut self) -> Self {
        self.bordered = true;
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Called on the first click. The owner arms it, or acts at once when nothing would be lost.
    pub fn on_arm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_arm = Some(callback(handler));
        self
    }

    /// Called on a click while it's armed.
    pub fn on_confirm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_confirm = Some(callback(handler));
        self
    }

    /// Called on a mouse press anywhere else while it's armed. The press goes no further, so
    /// backing out and doing something else take a click each.
    pub fn on_disarm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_disarm = Some(callback(handler));
        self
    }
}

impl RenderOnce for ConfirmButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (tone, text) = match &self.state {
            ConfirmState::Idle => (Tone::Neutral, SharedString::default()),
            ConfirmState::Armed => (Tone::Error, self.question.clone()),
            ConfirmState::Running(doing) => (Tone::Error, doing.clone()),
            ConfirmState::Done(tone, said) => (*tone, said.clone()),
        };
        let red = matches!(self.state, ConfirmState::Armed | ConfirmState::Running(_));
        let density = cx.density();
        let (icon_size, radius) = match self.bordered {
            true => (IconSize::Small, density.radius_sm),
            false => (IconSize::Medium, density.radius_md),
        };
        // Bordered, it's spaced as a small `Button` is.
        let (pad, gap) = match self.bordered {
            true => (dp(8.), dp(8.)),
            false => ((HEIGHT - density.icon(icon_size)) / 2., dp(6.)),
        };
        // At rest it says nothing, so tests find it by its tooltip.
        let said = match (text.is_empty(), &self.tooltip) {
            (true, Some(tooltip)) => tooltip.clone(),
            _ => text.clone(),
        };
        let label = label(&self.id, text, red, pad, gap, window, cx);
        // Without an edge of its own, the outline lies over it, so asking doesn't move its icon.
        let ring = (!self.bordered).then(|| outcome::ring(&self.id, radius, tone, window, cx));
        let turn = transition(&child_id(&self.id, "turn"), red, window, cx);
        let colors = &cx.theme().colors;
        let icon_rest = (self.icon_color)(colors);
        let fill_rest = match self.bordered {
            true => colors.button_secondary,
            false => faded(colors.button_secondary, 0.),
        };
        let paint = move |red: bool| match red {
            true => (colors.diff_removed, colors.button_secondary),
            false => (icon_rest, fill_rest),
        };
        let ((icon_from, fill_from), (icon_to, fill_to)) = (paint(turn.from), paint(turn.to));
        let turning = turn.moved().then(|| turn.animation_id(&self.id, "turn"));
        let turned = move |delta: f32| {
            let delta = ease_out_quint()(delta);
            (
                mix(icon_from, icon_to, delta),
                mix(fill_from, fill_to, delta),
            )
        };
        let icon = match &self.state {
            ConfirmState::Running(_) => Spinner::new("busy")
                .size(icon_size)
                .color(colors.diff_removed)
                .into_any_element(),
            ConfirmState::Done(tone, _) if let Some(mark) = outcome::mark(*tone, icon_size, cx) => {
                mark.into_any_element()
            }
            _ => {
                let icon = Icon::new(self.icon).size(icon_size);
                match turning.clone() {
                    Some(id) => icon
                        .with_animation(id, Animation::new(TURN), move |icon, delta| {
                            icon.color(turned(delta).0)
                        })
                        .into_any_element(),
                    None => icon.color(icon_to).into_any_element(),
                }
            }
        };
        let hover = match self.bordered {
            true => colors.surface_selected,
            false => colors.surface_raised,
        };
        let armed = self.state == ConfirmState::Armed;
        let click = match self.state {
            ConfirmState::Armed => self.on_confirm,
            ConfirmState::Running(_) => None,
            ConfirmState::Idle | ConfirmState::Done(..) => self.on_arm,
        };
        let id = self.id.clone();
        let button = div()
            .debug_selector(|| format!("confirm:{said}"))
            .id(self.id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(HEIGHT)
            .px(pad)
            .rounded(radius)
            .child(icon)
            .children(label)
            .children(ring)
            .when(!red, |button| button.hover(move |button| button.bg(hover)))
            .when_some(self.tooltip, |button, text| {
                button.tooltip(text_tooltip(text))
            })
            .on_click_callback(click)
            .when_some(self.on_disarm.filter(|_| armed), |button, disarm| {
                button.on_mouse_down_out(move |_, window, cx| {
                    cx.stop_propagation();
                    disarm((), window, cx)
                })
            });
        if self.bordered {
            // Its fill stays, and its edge takes the tone.
            let edge = Some(colors.border_subtle);
            let button = button.border_1().bg(fill_to);
            return outcome::outline(button, &id, edge, tone, window, cx);
        }
        match turning {
            Some(id) => button
                .with_animation(id, Animation::new(TURN), move |button, delta| {
                    button.bg(turned(delta).1)
                })
                .into_any_element(),
            None => button.bg(fill_to).into_any_element(),
        }
    }
}

/// How a label came to be what it is, which decides how it moves.
#[derive(Clone, Copy)]
enum Change {
    /// It had none: the edge stretches out and the label fades in behind it.
    Appears,
    /// It has none now: the label fades out as the edge comes back.
    Leaves,
    /// One label for another: the edge stretches to the new one's width.
    Swaps,
}

/// The label as last drawn, so the next can stretch from its width.
struct Shown {
    text: SharedString,
    /// The last label that wasn't empty, which shows while it leaves.
    kept: SharedString,
    width: Pixels,
    from: Pixels,
    change: Change,
    generation: usize,
}

/// `text` after the icon, `gap` from it, in red if `red`. When it changes, the button's right
/// edge stays put and it stretches left to its new width.
fn label(
    id: &ElementId,
    text: SharedString,
    red: bool,
    pad: Dp,
    gap: Dp,
    window: &mut Window,
    cx: &mut App,
) -> Option<gpui::AnyElement> {
    let density = cx.density();
    let size = density.small;
    let rem = window.rem_size();
    // Up to the right edge, where the button's own padding takes over.
    let end = END - pad.min(END);
    let width = match text.is_empty() {
        true => Pixels::ZERO,
        false => {
            let words = outcome::text_width(&text, size, FontWeight::MEDIUM, window);
            gap.to_pixels(rem) + words + end.to_pixels(rem)
        }
    };
    let state = window.use_keyed_state(child_id(id, "label"), cx, |_, _| Shown {
        text: text.clone(),
        kept: text.clone(),
        width,
        from: width,
        change: Change::Swaps,
        generation: 0,
    });
    let (kept, from, change, generation) = state.update(cx, |shown, _| {
        if shown.text != text {
            shown.change = match (shown.text.is_empty(), text.is_empty()) {
                (true, false) => Change::Appears,
                (false, true) => Change::Leaves,
                _ => Change::Swaps,
            };
            shown.from = shown.width;
            shown.generation += 1;
        }
        if !text.is_empty() {
            shown.kept = text.clone();
        }
        shown.text = text.clone();
        shown.width = width;
        (
            shown.kept.clone(),
            shown.from,
            shown.change,
            shown.generation,
        )
    });
    if kept.is_empty() || (generation == 0 && text.is_empty()) {
        return None;
    }
    let colors = &cx.theme().colors;
    let label = div()
        .flex_none()
        .overflow_hidden()
        .whitespace_nowrap()
        .pl(gap)
        .pr(end)
        .typeset(size)
        .font_weight(FontWeight::MEDIUM)
        .text_color(match red {
            true => colors.diff_removed,
            false => colors.text,
        })
        .child(kept);
    if generation == 0 {
        return Some(label.into_any_element());
    }
    let total = LABEL_LAG + LABEL_SLIDE;
    let ease = ease_out_quint();
    let label = label.with_animation(
        child_id(id, format!("label-{generation}")),
        Animation::new(total),
        move |label, delta| {
            let elapsed = total.mul_f32(delta);
            let progress = |since: Duration, over: Duration| {
                let into = elapsed.saturating_sub(since).as_secs_f32() / over.as_secs_f32();
                ease(into.min(1.))
            };
            let (shown, slid) = match change {
                Change::Appears => (
                    progress(LABEL_LAG, LABEL_FADE),
                    progress(LABEL_LAG, LABEL_SLIDE),
                ),
                Change::Leaves => (
                    1. - progress(Duration::ZERO, LABEL_FADE),
                    1. - progress(Duration::ZERO, LABEL_SLIDE),
                ),
                Change::Swaps => (1., 1.),
            };
            let label = label.opacity(shown).pl(gap + SLIDE * (1. - slid));
            match (delta < 1., change) {
                (true, _) | (false, Change::Leaves) => {
                    let stretched = progress(Duration::ZERO, STRETCH);
                    label.w(from + (width - from) * stretched)
                }
                // Let go of the width once it's reached, so the label keeps its own.
                (false, _) => label,
            }
        },
    );
    Some(label.into_any_element())
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use strum::{IntoStaticStr, VariantArray};

    #[derive(Clone, Copy, VariantArray, IntoStaticStr)]
    enum Shape {
        Idle,
        Armed,
        Running,
        Done,
        Failed,
    }

    #[derive(Clone, Copy, VariantArray, IntoStaticStr)]
    enum Kind {
        #[strum(serialize = "A row's trash")]
        Trash,
        #[strum(serialize = "Abort in a header")]
        Abort,
    }

    vec![
        mock::Mock::component("confirm_button", "gallery", || {
            crate::Gallery::new("ConfirmButton")
                .matrix("States", Kind::VARIANTS, Shape::VARIANTS, |kind, shape| {
                    // Each its own, so no two share an animation's state.
                    let id = format!("{}-{}", <&str>::from(kind), <&str>::from(shape));
                    let button = match kind {
                        Kind::Trash => ConfirmButton::new(id, IconName::Trash2, "Delete?")
                            .tooltip("Delete worktree"),
                        Kind::Abort => ConfirmButton::new(id, IconName::X, "Abort rebase?")
                            .icon_color(|colors| colors.diff_removed)
                            .bordered(),
                    };
                    let (running, done, failed) = match kind {
                        Kind::Trash => ("Deleting…", "Deleted", "Couldn't delete"),
                        Kind::Abort => ("Aborting…", "Aborted", "Couldn't abort"),
                    };
                    let state = match shape {
                        Shape::Idle => ConfirmState::Idle,
                        Shape::Armed => ConfirmState::Armed,
                        Shape::Running => ConfirmState::Running(running.into()),
                        Shape::Done => ConfirmState::Done(Tone::Success, done.into()),
                        Shape::Failed => ConfirmState::Done(Tone::Error, failed.into()),
                    };
                    // Right-aligned, as the button stands, so it stretches to the left.
                    let cell = div().flex().justify_end().w(dp(160.));
                    cell.child(button.state(state)).into_any_element()
                })
                .into_any_element()
        })
        .size(1024., 240.),
    ]
}
