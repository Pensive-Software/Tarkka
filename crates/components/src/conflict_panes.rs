//! The parts of the three panes a conflicted file opens in: the names over them, and each row
//! with ours, the result and theirs side by side, where a side's lines can cross into the result.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, ElementId, SharedString, Window, div, ease_out_quint, prelude::*,
    relative,
};
use theme::{ActiveTheme, HAIRLINE, Typeset, dp};

use crate::{
    Animate, Answer, AnswerButtons, ConflictEdge, DiffRow, LineKind, SideName,
    conflict_row::{answer_bar, current_mark},
    fade_cut,
    transition::transition,
};

/// Which of the side panes something is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// On the left.
    Ours,
    /// On the right.
    Theirs,
}

/// The names over the three panes: whose text each holds, and what Git calls a side or which
/// file the result is.
#[derive(IntoElement)]
pub struct PaneHeads {
    ours: SharedString,
    file: SharedString,
    theirs: SharedString,
    note: Option<(ElementId, SharedString, bool)>,
}

impl PaneHeads {
    /// How long the note takes to fade in or out.
    const FADE: Duration = Duration::from_millis(180);

    /// What Git calls `ours` and `theirs`, and the name of the result's `file`.
    pub fn new(
        ours: impl Into<SharedString>,
        file: impl Into<SharedString>,
        theirs: impl Into<SharedString>,
    ) -> Self {
        Self {
            ours: ours.into(),
            file: file.into(),
            theirs: theirs.into(),
            note: None,
        }
    }

    /// A `note` at the far end of the result's name, which fades in while it's `shown`. `id` names
    /// the animation.
    pub fn note(
        mut self,
        id: impl Into<ElementId>,
        note: impl Into<SharedString>,
        shown: bool,
    ) -> Self {
        self.note = Some((id.into(), note.into(), shown));
        self
    }
}

impl RenderOnce for PaneHeads {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let note = self.note.map(|(id, note, shown)| {
            let change = transition(&id, shown, window, cx);
            let opacity = |shown| if shown { 1. } else { 0. };
            let (from, to) = (opacity(change.from), opacity(change.to));
            let note = div()
                .flex_none()
                .ml_auto()
                .pl_2()
                .pr_3()
                .font_family(cx.theme().fonts.ui.clone())
                .typeset(cx.density().small)
                .text_color(cx.theme().colors.text_faint)
                .debug_selector(|| format!("pane-note:{note}"))
                .child(note);
            match change.moved() {
                true => note
                    .animate(
                        change.animation_id(&id, "fade"),
                        Animation::new(Self::FADE).with_easing(ease_out_quint()),
                        move |note, delta| note.opacity(from + (to - from) * delta),
                    )
                    .into_any_element(),
                false => note.opacity(to).into_any_element(),
            }
        });
        let colors = &cx.theme().colors;
        let result = SideName::new("Result", self.file).color(|colors| colors.text_strong);
        let head = |name: SideName| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .pl_3()
                .overflow_hidden()
                .border_color(colors.border_subtle)
                .child(
                    div().flex().min_w_0().overflow_hidden().child(
                        div()
                            .relative()
                            .flex()
                            .flex_none()
                            .child(name)
                            .child(fade_cut(|colors| colors.surface_app, cx)),
                    ),
                )
        };
        div()
            .flex()
            .flex_none()
            .w_full()
            .h(cx.density().row_height)
            .mb_1()
            .border_b_1()
            .border_color(colors.border_subtle)
            .child(head(SideName::new("Ours", self.ours)))
            .child(head(result).border_l_1().children(note))
            .child(head(SideName::new("Theirs", self.theirs)).border_l_1())
    }
}

/// An accepted side's line on its way into the result.
struct Crossing {
    id: ElementId,
    from: Pane,
    /// How many rows up it starts, and lands.
    up: [usize; 2],
    line: AnyElement,
}

/// One row of the three panes: ours, the result and theirs side by side.
#[derive(IntoElement)]
pub struct PaneRow {
    panes: [AnyElement; 3],
    top: [Option<ConflictEdge>; 3],
    bottom: [Option<ConflictEdge>; 3],
    crossing: Option<Crossing>,
    awaits: bool,
    current: bool,
}

impl PaneRow {
    /// How long a line takes to cross from a side into the result.
    pub const SLIDE: Duration = Duration::from_millis(240);

    pub fn new(ours: impl IntoElement, result: impl IntoElement, theirs: impl IntoElement) -> Self {
        Self {
            panes: [
                ours.into_any_element(),
                result.into_any_element(),
                theirs.into_any_element(),
            ],
            top: [None, None, None],
            bottom: [None, None, None],
            crossing: None,
            awaits: false,
            current: false,
        }
    }

    /// The edges of a conflict's frame along the `top` and `bottom` of each pane's part of the
    /// row: ours, the result, theirs.
    pub fn edges(
        mut self,
        top: [Option<ConflictEdge>; 3],
        bottom: [Option<ConflictEdge>; 3],
    ) -> Self {
        (self.top, self.bottom) = (top, bottom);
        self
    }

    /// Draws `line` crossing from the `from` pane, starting `up[0]` rows up, into the result,
    /// where it lands `up[1]` rows up. `id` names the animation, so each crossing starts from
    /// its beginning.
    pub fn crossing(
        mut self,
        id: impl Into<ElementId>,
        from: Pane,
        up: [usize; 2],
        line: impl IntoElement,
    ) -> Self {
        self.crossing = Some(Crossing {
            id: id.into(),
            from,
            up,
            line: line.into_any_element(),
        });
        self
    }

    /// Marks the row as part of the conflict a step went to.
    pub fn current(mut self, current: bool) -> Self {
        self.current = current;
        self
    }

    /// Hides what the result shows on the row, until the line crossing to it lands.
    pub fn awaits(mut self, awaits: bool) -> Self {
        self.awaits = awaits;
        self
    }
}

impl RenderOnce for PaneRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let height = cx.density().code.height_of_lines(1, window);
        let crossing = self.crossing.map(|crossing| {
            let Crossing { id, from, up, line } = crossing;
            let start = match from {
                Pane::Ours => 0.,
                Pane::Theirs => 2. / 3.,
            };
            let copy = div()
                .absolute()
                .w(relative(1. / 3.))
                .min_h(height)
                .bg(colors.surface_app)
                .child(DiffRow::new(LineKind::Context, None, line).narrow(true));
            let slide = Animation::new(Self::SLIDE).with_easing(ease_out_quint());
            let [from_up, to_up] = up.map(|rows| rows as f32);
            copy.animate(id, slide, move |copy, delta| {
                copy.left(relative(start + (1. / 3. - start) * delta))
                    .top(height * -(from_up + (to_up - from_up) * delta))
            })
        });
        let edge = |edge| {
            div()
                .absolute()
                .left(-HAIRLINE)
                .right_0()
                .flex()
                .child(edge)
        };
        let awaits = self.awaits;
        let panes = self.panes.into_iter().zip(self.top).zip(self.bottom);
        let panes = panes.enumerate().map(|(nth, ((content, top), bottom))| {
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .border_color(colors.border_subtle)
                .when(nth > 0, |pane| pane.border_l_1())
                .child(
                    div()
                        .when(awaits && nth == 1, |content| content.invisible())
                        .child(content),
                )
                // Under a line shorter than the row, shaded like a gap.
                .child(div().flex_1().w_full().bg(colors.surface_panel))
                .children(top.map(|top| edge(top).top_0()))
                .children(bottom.map(|bottom| edge(bottom).bottom_0()))
        });
        div()
            .relative()
            .flex()
            .w_full()
            .children(panes)
            .when(self.current, |row| {
                row.child(current_mark(cx).absolute().top_0().left_0())
            })
            .children(crossing)
    }
}

/// The bar over one side of a conflict in its pane, which holds the `buttons` that answer for it
/// next to the result.
#[derive(IntoElement)]
pub struct AnswerBar {
    pane: Pane,
    answer: Option<Answer>,
    buttons: AnswerButtons,
    note: Option<SharedString>,
}

impl AnswerBar {
    pub fn new(pane: Pane, answer: Option<Answer>, buttons: AnswerButtons) -> Self {
        Self {
            pane,
            answer,
            buttons: buttons.answer(answer).mirrored(pane == Pane::Ours),
            note: None,
        }
    }

    /// What the side did, on the far side of the buttons from the result.
    pub fn note(mut self, note: Option<impl Into<SharedString>>) -> Self {
        self.note = note.map(Into::into);
        self
    }
}

impl RenderOnce for AnswerBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let bar = answer_bar(self.answer, cx).px(dp(6.));
        match self.pane {
            Pane::Ours => bar.justify_end().children(self.note).child(self.buttons),
            Pane::Theirs => bar.child(self.buttons).children(self.note),
        }
    }
}

/// The bar over what a conflict leaves in the result.
#[derive(IntoElement)]
pub struct ResultBar {
    outcome: Option<Answer>,
    note: Option<SharedString>,
}

impl ResultBar {
    /// `outcome` is dismissed when neither side went in, and None until the conflict is settled.
    pub fn new(outcome: Option<Answer>) -> Self {
        Self {
            outcome,
            note: None,
        }
    }

    /// What the result can't show by its lines, such as that there's no file.
    pub fn note(mut self, note: Option<impl Into<SharedString>>) -> Self {
        self.note = note.map(Into::into);
        self
    }
}

impl RenderOnce for ResultBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let note = self.note.map(|note| {
            div()
                .debug_selector(|| format!("result-note:{note}"))
                .child(note)
        });
        answer_bar(self.outcome, cx).px_3().children(note)
    }
}

/// A pane's row where it has no line beside the others' lines.
#[derive(IntoElement)]
pub struct PaneGap;

impl RenderOnce for PaneGap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .h(cx.density().code.height_of_lines(1, window))
            .w_full()
            .bg(cx.theme().colors.surface_panel)
    }
}

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
