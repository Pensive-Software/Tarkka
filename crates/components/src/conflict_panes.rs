//! The parts of the three panes a conflicted file opens in: the names over them, and each row
//! with ours, the result and theirs side by side, where a side's lines can cross into the result.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, ElementId, SharedString, Window, div, ease_out_quint, prelude::*,
    relative,
};
use theme::{ActiveTheme, HAIRLINE, dp};

use crate::{
    Animate, Answer, AnswerButtons, ConflictEdge, DiffRow, LineKind, SideName,
    conflict_row::answer_bar,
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
}

impl PaneHeads {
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
        }
    }
}

impl RenderOnce for PaneHeads {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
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
                .child(name)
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
            .child(head(result).border_l_1())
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

    /// Hides what the result shows on the row, until the line crossing to it lands.
    pub fn awaits(mut self, awaits: bool) -> Self {
        self.awaits = awaits;
        self
    }
}

impl RenderOnce for PaneRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let height = cx.density().code.line_height;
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
}

impl AnswerBar {
    pub fn new(pane: Pane, answer: Option<Answer>, buttons: AnswerButtons) -> Self {
        Self {
            pane,
            answer,
            buttons: buttons.answer(answer).mirrored(pane == Pane::Ours),
        }
    }
}

impl RenderOnce for AnswerBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        answer_bar(self.answer, cx)
            .px(dp(6.))
            .when(self.pane == Pane::Ours, |bar| bar.justify_end())
            .child(self.buttons)
    }
}

/// The bar over what a conflict leaves in the result, which says what went in.
#[derive(IntoElement)]
pub struct ResultBar {
    outcome: Option<Answer>,
    taken: SharedString,
}

impl ResultBar {
    /// `outcome` is dismissed when neither side went in, and None until the conflict is settled.
    pub fn new(outcome: Option<Answer>, taken: impl Into<SharedString>) -> Self {
        Self {
            outcome,
            taken: taken.into(),
        }
    }
}

impl RenderOnce for ResultBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        answer_bar(self.outcome, cx).px_3().child(self.taken)
    }
}

/// A pane's row where it has no line beside the others' lines.
#[derive(IntoElement)]
pub struct PaneGap;

impl RenderOnce for PaneGap {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .h(cx.density().code.line_height)
            .w_full()
            .bg(cx.theme().colors.surface_panel)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use theme::Typeset;

    use crate::IconName;

    /// A conflict in the three panes once ours and theirs have `answers`, or with theirs
    /// `crossing` into the result. Panes too slim for their lines `wrap` them.
    #[derive(IntoElement)]
    struct Sample {
        answers: [Option<Answer>; 2],
        crossing: bool,
        wrap: bool,
    }

    impl RenderOnce for Sample {
        fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
            let theme = cx.theme();
            let line = |kind, number, text: &'static str| {
                DiffRow::new(kind, number, text)
                    .narrow(true)
                    .into_any_element()
            };
            let plain = |number, text| line(LineKind::Context, Some(number), text);
            let gap = || PaneGap.into_any_element();
            let [ours, theirs] = self.answers;
            let settled = ours.and(theirs);
            let taken = ours == Some(Answer::Accepted);
            let side = |answer, kind, number, text| {
                let dismissed = answer == Some(Answer::Dismissed);
                let kind = if dismissed { LineKind::Context } else { kind };
                div()
                    .when(dismissed, |line| {
                        line.text_color(theme.colors.text_disabled)
                    })
                    .child(line(kind, number, text))
            };
            let bar = |id: &'static str, pane, answer, arrow| {
                AnswerBar::new(pane, answer, AnswerButtons::new(id, arrow))
            };
            let outcome = settled.map(|_| match taken {
                true => Answer::Accepted,
                false => Answer::Dismissed,
            });
            let edges = |at: &'static str, result: bool| {
                let edge = |pane, answer| {
                    ConflictEdge::new(ElementId::Name(format!("{at}-{pane}").into()), answer)
                };
                let result = result.then(|| edge("result", outcome));
                [
                    Some(edge("ours", ours)),
                    result,
                    Some(edge("theirs", theirs)),
                ]
            };
            let none = || [None, None, None];
            let under_taken = || [None, Some(ConflictEdge::new("taken", None)), None];
            let went_in = match (taken, settled) {
                (true, _) => "Ours",
                (false, Some(_)) => "Neither side",
                (false, None) => "",
            };
            let landed = match (taken, settled) {
                (false, _) => gap(),
                (true, None) => line(LineKind::Context, None, "    size.round()"),
                (true, Some(_)) => plain(2, "    size.round()"),
            };
            div()
                .w(if self.wrap { dp(720.) } else { dp(900.) })
                .py_1()
                .when(!self.wrap, |panes| panes.whitespace_nowrap())
                .font_family(theme.fonts.code.clone())
                .typeset(cx.density().code)
                .text_color(theme.colors.text)
                .child(PaneHeads::new("HEAD", "scale.rs", "feat/min-size"))
                .child(PaneRow::new(
                    plain(1, "fn scale(base: f32) -> f32 {"),
                    plain(1, "fn scale(base: f32) -> f32 {"),
                    plain(1, "fn scale(base: f32) -> f32 {"),
                ))
                .child(PaneRow::new(
                    gap(),
                    gap(),
                    plain(2, "    // Never below MIN."),
                ))
                .child(
                    PaneRow::new(
                        bar("ours", Pane::Ours, ours, IconName::ChevronsRight),
                        ResultBar::new(outcome, went_in),
                        bar("theirs", Pane::Theirs, theirs, IconName::ChevronsLeft),
                    )
                    .edges(edges("top", true), none()),
                )
                .child(
                    PaneRow::new(
                        side(ours, LineKind::Removed, None, "    size"),
                        landed,
                        side(theirs, LineKind::Removed, None, "    size"),
                    )
                    .when(taken && settled.is_none(), |row| {
                        row.edges(none(), under_taken())
                    })
                    .awaits(self.crossing),
                )
                .child(
                    PaneRow::new(
                        side(ours, LineKind::Added, Some(3), "    size.round()"),
                        gap(),
                        side(
                            theirs,
                            LineKind::Added,
                            Some(3),
                            "    let size = size.max(MIN);",
                        ),
                    )
                    .when(self.crossing, |row| {
                        let line = "    let size = size.max(MIN);";
                        row.crossing("crossing", Pane::Theirs, [0, 1], line)
                    }),
                )
                .child(
                    PaneRow::new(
                        gap(),
                        gap(),
                        side(theirs, LineKind::Added, Some(4), "    size.round()"),
                    )
                    .edges(none(), edges("bottom", settled.is_some())),
                )
                .child(PaneRow::new(plain(4, "}"), plain(4, "}"), plain(5, "}")))
        }
    }

    fn sample(answers: [Option<Answer>; 2], crossing: bool, wrap: bool) -> AnyElement {
        Sample {
            answers,
            crossing,
            wrap,
        }
        .into_any_element()
    }

    vec![
        mock::Mock::component("conflict_panes", "gallery", || {
            let (accepted, dismissed) = (Some(Answer::Accepted), Some(Answer::Dismissed));
            crate::Gallery::new("Conflict panes")
                .section(
                    "A conflict lined up with each side",
                    [("Both sides waiting", sample([None, None], false, false))],
                )
                .section(
                    "Once a side has its answer",
                    [
                        ("Ours accepted", sample([accepted, None], false, false)),
                        (
                            "Theirs crossing into the result",
                            sample([None, None], true, false),
                        ),
                    ],
                )
                .section(
                    "Once both have",
                    [
                        (
                            "Ours accepted, theirs dismissed",
                            sample([accepted, dismissed], false, false),
                        ),
                        ("Neither", sample([dismissed, dismissed], false, false)),
                    ],
                )
                .section(
                    "Lines that wrap",
                    [(
                        "A row is as tall as its tallest line, shaded under the shorter ones",
                        sample([None, None], false, true),
                    )],
                )
                .into_any_element()
        })
        .size(1000., 1800.),
    ]
}
