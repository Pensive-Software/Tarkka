//! How a control shows how its last use went, on the control itself: its outline eases to the
//! tone's hue and back, and its label eases to the width of the next one.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, Div, ElementId, FontWeight, Hsla, Pixels, SharedString, Window,
    div, ease_in_out, prelude::*,
};
use theme::{ActiveTheme, Dp, IconSize, TextSize, faded};

use crate::{
    Animate, Icon, Tone, child_id,
    transition::{mix, transition},
};

/// How long an icon or a tooltip says that it copied.
pub const COPIED_FOR: Duration = Duration::from_secs(1);
/// How long a labeled button says what it did.
pub const DONE_FOR: Duration = Duration::from_millis(1500);
/// How long something says that it was sent.
pub const SENT_FOR: Duration = Duration::from_secs(3);
/// How long the outline and the label take to change.
const EASE: Duration = Duration::from_millis(250);

/// `control`'s border in `rest`, or in `tone`'s outline while it shows one, easing between them.
/// With no `rest`, the border is clear unless it shows a tone. The control sets its border's width.
pub(crate) fn outline<E: Styled + IntoElement + 'static>(
    control: E,
    id: &ElementId,
    rest: Option<Hsla>,
    tone: Tone,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    filled_outline(control, id, rest, None, tone, window, cx)
}

/// [`outline`] for a control whose `fill` changes with its tone, easing between those too.
pub(crate) fn filled_outline<E: Styled + IntoElement + 'static>(
    control: E,
    id: &ElementId,
    rest: Option<Hsla>,
    fill: Option<Hsla>,
    tone: Tone,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let change = transition(&child_id(id, "outline"), (tone, fill), window, cx);
    let ((was, filled), (tone, fill)) = (change.from, change.to);
    let colors = &cx.theme().colors;
    // Without an outline at rest, a tone fades in from its own hue rather than from gray.
    let shown = if tone == Tone::Neutral { was } else { tone };
    let color = |tone: Tone| match (tone, rest) {
        (Tone::Neutral, Some(rest)) => rest,
        (Tone::Neutral, None) => faded(shown.outline(colors), 0.),
        (tone, _) => tone.outline(colors),
    };
    let (from, to) = (color(was), color(tone));
    if change.moved() && was != tone {
        control
            .animate(
                change.animation_id(id, "outline"),
                Animation::new(EASE).with_easing(ease_in_out),
                move |control, delta| {
                    let fill = filled.zip(fill);
                    let control = control.border_color(mix(from, to, delta));
                    control.when_some(fill, |it, (from, to)| it.bg(mix(from, to, delta)))
                },
            )
            .into_any_element()
    } else {
        control.border_color(to).into_any_element()
    }
}

/// An outline over a control that has none of its own, rounded by `radius`, for while it shows a
/// tone. It takes no room, so the control's layout stays put.
pub(crate) fn ring(
    id: &ElementId,
    radius: Dp,
    tone: Tone,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let ring = div().absolute().inset_0().rounded(radius).border_1();
    outline(ring, id, None, tone, window, cx)
}

/// The mark a success or a failure shows in place of a control's icon. A hint leaves the icon be.
pub(crate) fn mark(tone: Tone, size: IconSize, cx: &App) -> Option<Icon> {
    match tone {
        Tone::Success | Tone::Error => tone.icon(size, &cx.theme().colors),
        Tone::Neutral | Tone::Warning => None,
    }
}

pub(crate) fn fade_in(id: ElementId, outcome: Div) -> AnyElement {
    outcome
        .animate(
            id,
            Animation::new(EASE).with_easing(ease_in_out),
            |outcome, delta| outcome.opacity(delta),
        )
        .into_any_element()
}

/// `rest`, or `said` centered over it while `shown`, fading from one to the other. It keeps
/// `rest`'s size, so nothing around the control with `id` moves.
pub(crate) fn said_over(
    id: &ElementId,
    rest: Div,
    said: Div,
    shown: bool,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let change = transition(&child_id(id, "said"), shown, window, cx);
    let fade = |layer: Div, part, shows: bool| {
        let opacity = move |delta: f32| if shows { delta } else { 1. - delta };
        if change.moved() {
            layer
                .animate(
                    change.animation_id(id, part),
                    Animation::new(EASE).with_easing(ease_in_out),
                    move |layer, delta| layer.opacity(opacity(delta)),
                )
                .into_any_element()
        } else {
            layer.opacity(opacity(1.)).into_any_element()
        }
    };
    let said = said.absolute().inset_0().justify_center();
    div()
        .relative()
        .child(fade(rest, "rest", !shown))
        .child(fade(said, "done", shown))
}

/// The last label a control showed, how wide it was and the tone it was in, so a new one can ease
/// from that width.
struct Label {
    text: SharedString,
    tone: Tone,
    width: Pixels,
    from: Pixels,
    generation: usize,
}

/// `text` set in `size` and `weight`. When the control with `id` changes tone, such as from
/// "Committing…" to "Committed", it eases from the old label's width and fades in. A label that
/// changes in the same tone, such as a count, changes at once.
pub(crate) fn label(
    id: &ElementId,
    text: SharedString,
    tone: Tone,
    size: TextSize,
    weight: FontWeight,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let width = text_width(&text, size, weight, window);
    let state = window.use_keyed_state(child_id(id, "label"), cx, |_, _| Label {
        text: text.clone(),
        tone,
        width,
        from: width,
        generation: 0,
    });
    let (from, generation) = state.update(cx, |label, _| {
        if label.text != text && label.tone != tone {
            label.from = label.width;
            label.generation += 1;
        }
        label.text = text.clone();
        label.tone = tone;
        label.width = width;
        (label.from, label.generation)
    });
    let label = div().flex_none().whitespace_nowrap().child(text);
    if generation == 0 {
        return label.into_any_element();
    }
    label
        .overflow_hidden()
        .animate(
            child_id(id, format!("label-{generation}")),
            Animation::new(EASE).with_easing(ease_in_out),
            // Let go of the width once it's reached, so the label keeps its own.
            move |label, delta| match delta < 1. {
                true => label.w(from + (width - from) * delta).opacity(delta),
                false => label,
            },
        )
        .into_any_element()
}

/// How wide `text` is in `size` and `weight`, in the font the element being drawn inherits.
pub(crate) fn text_width(
    text: &SharedString,
    size: TextSize,
    weight: FontWeight,
    window: &Window,
) -> Pixels {
    let mut style = window.text_style();
    style.font_weight = weight;
    let run = style.to_run(text.len());
    let font_size = size.size.to_pixels(window.rem_size());
    let line = window
        .text_system()
        .shape_line(text.clone(), font_size, &[run], None);
    line.width
}
