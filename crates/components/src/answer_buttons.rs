//! A conflict side's two answers joined in one control, an arrow that takes the side and an X
//! that leaves it out. Once it has its answer, the half that gave it shows that, and the other half
//! takes it back, so a second click in the same place never does.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, Div, ElementId, Hsla, Stateful, Window, div, ease_out_quint,
    prelude::*,
};
use strum::{IntoStaticStr, VariantArray};
use theme::{ActiveTheme, IconSize, ThemeColors, Typeset, dp};

use crate::{
    Animate, Callback, DrawnApart as _, Icon, IconName, child_id, tooltip::text_tooltip,
    transition::transition,
};

/// How long the control, and the frame around its conflict, take to show a new answer.
pub(crate) const TURN: Duration = Duration::from_millis(160);

/// What a side of a conflict was answered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray, IntoStaticStr)]
pub enum Answer {
    /// It goes into the result.
    Accepted,
    /// It's left out.
    Dismissed,
}

/// The hue of what frames a side with `answer`, or one that waits for it.
pub(crate) fn answer_hue(answer: Option<Answer>, colors: &ThemeColors) -> Hsla {
    match answer {
        None => colors.diff_modified,
        Some(Answer::Accepted) => colors.diff_added,
        Some(Answer::Dismissed) => colors.text_disabled,
    }
}

/// The fill behind the bar over a side with `answer`, or one that waits for it.
pub(crate) fn answer_fill(answer: Option<Answer>, colors: &ThemeColors) -> Hsla {
    match answer {
        None => colors.conflict_fill,
        Some(Answer::Accepted) => colors.diff_added_line,
        Some(Answer::Dismissed) => colors.surface_panel,
    }
}

#[derive(IntoElement)]
pub struct AnswerButtons {
    id: ElementId,
    arrow: IconName,
    answer: Option<Answer>,
    mirrored: bool,
    joins: bool,
    on_answer: Option<Callback<Option<Answer>>>,
}

impl AnswerButtons {
    /// `arrow` points from the side to where its lines go.
    pub fn new(id: impl Into<ElementId>, arrow: IconName) -> Self {
        Self {
            id: id.into(),
            arrow,
            answer: None,
            mirrored: false,
            joins: false,
            on_answer: None,
        }
    }

    /// The X first, so the arrow sits next to where it points, for a side on the left. The
    /// answer's word goes before the control.
    pub fn mirrored(mut self, mirrored: bool) -> Self {
        self.mirrored = mirrored;
        self
    }

    /// The answer the side has.
    pub fn answer(mut self, answer: Option<Answer>) -> Self {
        self.answer = answer;
        self
    }

    /// Whether the other side was accepted, so a dismissed one shows its arrow in place of the
    /// button that takes the answer back, to go into the result with it.
    pub fn joins(mut self, joins: bool) -> Self {
        self.joins = joins;
        self
    }

    /// Calls `handler` with the answer clicked, or None to take back the one the side has.
    pub fn on_answer(
        mut self,
        handler: impl Fn(Option<Answer>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_answer = Some(std::rc::Rc::new(handler));
        self
    }

    /// The half that answers with `to` on a click.
    fn button(
        &self,
        to: Option<Answer>,
        icon: AnyElement,
        color: Hsla,
        colors: &ThemeColors,
    ) -> Stateful<Div> {
        let (part, tooltip) = match to {
            Some(Answer::Accepted) if self.joins => ("accept", "Accept this side too"),
            Some(Answer::Accepted) => ("accept", "Accept this side"),
            Some(Answer::Dismissed) => ("dismiss", "Dismiss this side"),
            None => ("undo", "Undo"),
        };
        let (hover, strong) = (colors.surface_selected, colors.text_strong);
        half()
            .id(child_id(&self.id, part))
            .debug_selector(|| format!("{part}:{}", self.id))
            .text_color(color)
            .hover(move |half| half.bg(hover).text_color(strong))
            .child(icon)
            .with_tooltip(text_tooltip(tooltip.into()))
            .when_some(self.on_answer.clone(), |half, on_answer| {
                half.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    // The first click of a double click already changed what this half does.
                    if event.click_count() <= 1 {
                        on_answer(to, window, cx);
                    }
                })
            })
    }
}

fn half() -> Div {
    div()
        .flex()
        .h_full()
        .w(dp(27.))
        .items_center()
        .justify_center()
}

impl RenderOnce for AnswerButtons {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let change = transition(&self.id, self.answer, window, cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let icon = |icon: IconName, color: Hsla| {
            let shown = div().child(Icon::new(icon).size(IconSize::Medium).color(color));
            if !change.moved() {
                return shown.into_any_element();
            }
            let id = change.animation_id(&self.id, <&str>::from(icon));
            let fade = Animation::new(TURN).with_easing(ease_out_quint());
            (shown.animate(id, fade, |shown, delta| shown.opacity(delta))).into_any_element()
        };
        let muted = colors.text_muted;
        let accept = || {
            let (to, strong) = (Some(Answer::Accepted), colors.text_strong);
            self.button(to, icon(self.arrow, strong), strong, colors)
        };
        let undo = || self.button(None, icon(IconName::Undo2, muted), muted, colors);
        let (left, right) = match self.answer {
            None => {
                let (accept, dismiss) = (accept(), Some(Answer::Dismissed));
                let dismiss = self.button(dismiss, icon(IconName::X, muted), muted, colors);
                if self.mirrored {
                    (dismiss.into_any_element(), accept)
                } else {
                    (accept.into_any_element(), dismiss)
                }
            }
            Some(answer) => {
                let mark = match answer {
                    Answer::Accepted => IconName::Check,
                    Answer::Dismissed => IconName::X,
                };
                let taken = answer == Answer::Accepted;
                let done = half()
                    .id(child_id(&self.id, "answer"))
                    .when(taken, |half| half.bg(colors.diff_added_line))
                    .child(icon(mark, answer_hue(Some(answer), colors)));
                let other = match self.joins && !taken {
                    true => accept(),
                    false => undo(),
                };
                if taken == self.mirrored {
                    (other.into_any_element(), done)
                } else {
                    (done.into_any_element(), other)
                }
            }
        };
        let outline = match self.answer {
            Some(Answer::Accepted) => colors.diff_added,
            _ => colors.control_outline,
        };
        let control = div()
            .flex()
            .flex_none()
            .h(dp(22.))
            .border_1()
            .border_color(outline)
            .rounded(density.radius_sm)
            .overflow_hidden()
            .bg(colors.surface_raised)
            .child(left)
            .child(right.border_l_1().border_color(outline));
        let word = self.answer.map(|answer| {
            div()
                .typeset(density.small)
                .text_color(match answer {
                    Answer::Accepted => colors.diff_added,
                    Answer::Dismissed => colors.text_faint,
                })
                .child(<&str>::from(answer))
        });
        div()
            .flex()
            .flex_none()
            .when(self.mirrored, |row| row.flex_row_reverse())
            .items_center()
            .gap_2()
            .child(control)
            .children(word)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
