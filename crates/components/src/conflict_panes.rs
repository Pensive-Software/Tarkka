//! The parts of the three panes a conflicted file opens in: the names over them, and each row
//! with ours, the result and theirs side by side, where a side's lines can cross into the result.

use std::time::Duration;

use gpui::{
    Animation, AnyElement, App, CursorStyle, ElementId, MouseButton, SharedString, Window, div,
    ease_out_quint, prelude::*, relative,
};
use theme::{ActiveTheme, Dp, HAIRLINE, Typeset, dp};

use crate::{Animate, DiffRow, LineKind, SideName};

/// Which of the side panes something is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// On the left.
    Ours,
    /// On the right.
    Theirs,
}

/// The width of the slot between a side's lines and the result, where its answer buttons sit.
fn answer_slot(cx: &App) -> Dp {
    cx.density().code.line_height * 2. + dp(8.)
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
    rise: usize,
    line: AnyElement,
}

/// One row of the three panes: ours, the result and theirs side by side.
#[derive(IntoElement)]
pub struct PaneRow {
    ours: AnyElement,
    result: AnyElement,
    theirs: AnyElement,
    /// The row is in a conflict's band, with its edge above when the first is true and under it
    /// when the second is.
    band: Option<(bool, bool)>,
    crossing: Option<Crossing>,
    awaits: bool,
}

impl PaneRow {
    /// How long a line takes to cross from a side into the result.
    pub const SLIDE: Duration = Duration::from_millis(240);

    pub fn new(ours: impl IntoElement, result: impl IntoElement, theirs: impl IntoElement) -> Self {
        Self {
            ours: ours.into_any_element(),
            result: result.into_any_element(),
            theirs: theirs.into_any_element(),
            band: None,
            crossing: None,
            awaits: false,
        }
    }

    /// Marks the row as part of a conflict's band, which fills the result, edged above when it's
    /// the band's `top` row and under when it's the `bottom` one. The result's [`DiffRow`] should
    /// [`grow`](DiffRow::grow), so its bar runs down a row a side's longer line makes taller.
    pub fn band(mut self, top: bool, bottom: bool) -> Self {
        self.band = Some((top, bottom));
        self
    }

    /// Draws `line` crossing from the `from` pane into the result, where it lands `rise` lines
    /// up. `id` names the animation, so each crossing starts from its beginning.
    pub fn crossing(
        mut self,
        id: impl Into<ElementId>,
        from: Pane,
        rise: usize,
        line: impl IntoElement,
    ) -> Self {
        self.crossing = Some(Crossing {
            id: id.into(),
            from,
            rise,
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
        let (top, bottom) = self.band.unwrap_or_default();
        let in_band = self.band.is_some();
        // Under a line shorter than the row, shaded like a gap.
        let gap = || div().flex_1().w_full().bg(colors.surface_panel);
        let edge = || {
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(HAIRLINE)
                .bg(colors.warning_outline)
        };
        let pane = || {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .border_color(colors.border_subtle)
        };
        let crossing = self.crossing.map(
            |Crossing {
                 id,
                 from,
                 rise,
                 line,
             }| {
                let height = cx.density().code.line_height;
                // Theirs starts past the slot its buttons are in.
                let (start, slot) = match from {
                    Pane::Theirs => (2. / 3., answer_slot(cx)),
                    Pane::Ours => (0., dp(0.)),
                };
                let copy = div()
                    .absolute()
                    .w(relative(1. / 3.))
                    .min_h(height)
                    .bg(colors.surface_app)
                    .child(
                        div()
                            .size_full()
                            .bg(colors.conflict_fill)
                            .child(DiffRow::new(LineKind::Conflict, None, line).narrow(true)),
                    );
                let slide = Animation::new(Self::SLIDE).with_easing(ease_out_quint());
                copy.animate(id, slide, move |copy, delta| {
                    copy.left(relative(start + (1. / 3. - start) * delta))
                        .top(height * (-(rise as f32) * delta))
                        .ml(slot * (1. - delta))
                })
            },
        );
        let result = pane()
            .border_l_1()
            .when(in_band, |result| result.bg(colors.conflict_fill))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .when(self.awaits, |result| result.invisible())
                    .child(self.result)
                    .when(!in_band, |result| result.child(gap())),
            );
        div()
            .relative()
            .flex()
            .w_full()
            .child(pane().child(self.ours).child(gap()))
            .child(result)
            .child(pane().border_l_1().child(self.theirs).child(gap()))
            .when(top, |row| row.child(edge().top_0()))
            .when(bottom, |row| row.child(edge().bottom_0()))
            .children(crossing)
    }
}

/// A side's line in its pane, with the slot for the side's answer buttons on the result's side
/// of it. It's only there to read, so a click on it never reaches the editor.
#[derive(IntoElement)]
pub struct PaneLine {
    pane: Pane,
    line: DiffRow,
    answers: Option<AnyElement>,
}

impl PaneLine {
    /// The line in `pane`, drawn as a diff row of `kind` with its `number` and `content`.
    pub fn new(
        pane: Pane,
        kind: LineKind,
        number: Option<usize>,
        content: impl IntoElement,
    ) -> Self {
        Self {
            pane,
            line: DiffRow::new(kind, number, content).narrow(true),
            answers: None,
        }
    }

    /// Marks each row after the first in the number column, for a line that wraps.
    pub fn marks(mut self, marks: bool) -> Self {
        self.line = self.line.marks(marks);
        self
    }

    /// Fills the slot, as the first line of a conflict does with the side's answer buttons.
    pub fn answers(mut self, answers: impl IntoElement) -> Self {
        self.answers = Some(answers.into_any_element());
        self
    }
}

impl RenderOnce for PaneLine {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let slot = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(answer_slot(cx))
            .h(cx.density().code.line_height)
            .children(self.answers);
        let line = div().flex_1().min_w_0().child(self.line);
        div()
            .flex()
            .w_full()
            .min_h(cx.density().code.line_height)
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .map(|row| match self.pane {
                Pane::Ours => row.child(line).child(slot),
                Pane::Theirs => row.child(slot).child(line),
            })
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

/// What the result shows in a conflict's band before either side is accepted.
#[derive(IntoElement)]
pub struct Unresolved;

impl RenderOnce for Unresolved {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .flex()
            .items_center()
            .h(cx.density().code.line_height)
            .font_family(theme.fonts.ui.clone())
            .typeset(cx.density().small)
            .text_color(theme.colors.text_faint)
            .child("Unresolved")
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::{Answer, AnswerButtons, IconName};

    /// A conflict in the three panes, with ours `answered` and theirs waiting, or theirs `crossing`
    /// into the result. Panes too slim for their lines `wrap` them.
    #[derive(IntoElement)]
    struct Sample {
        answered: Option<Answer>,
        crossing: bool,
        wrap: bool,
    }

    impl RenderOnce for Sample {
        fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
            let theme = cx.theme();
            let side =
                |pane, kind, number, text: &'static str| PaneLine::new(pane, kind, number, text);
            let result =
                |kind, number, text: &'static str| DiffRow::new(kind, number, text).narrow(true);
            let answers = |id: &'static str, pane| {
                let (arrow, mirrored) = match pane {
                    Pane::Ours => (IconName::ChevronsRight, true),
                    Pane::Theirs => (IconName::ChevronsLeft, false),
                };
                AnswerButtons::new(id, arrow)
                    .compact(true)
                    .mirrored(mirrored)
            };
            let accepted = self.answered == Some(Answer::Accepted);
            let first_band = if accepted {
                result(LineKind::Conflict, None, "    size.round()")
                    .grow(true)
                    .into_any_element()
            } else {
                DiffRow::new(LineKind::Conflict, None, Unresolved)
                    .narrow(true)
                    .grow(true)
                    .into_any_element()
            };
            let first = PaneRow::new(
                side(Pane::Ours, LineKind::Removed, None, "    size")
                    .answers(answers("ours", Pane::Ours).answer(self.answered)),
                first_band,
                side(Pane::Theirs, LineKind::Removed, None, "    size")
                    .answers(answers("theirs", Pane::Theirs)),
            )
            .band(true, false)
            .awaits(self.crossing);
            let second = PaneRow::new(
                side(Pane::Ours, LineKind::Added, Some(3), "    size.round()"),
                DiffRow::new(LineKind::Conflict, None, div())
                    .narrow(true)
                    .grow(true),
                side(
                    Pane::Theirs,
                    LineKind::Added,
                    Some(3),
                    "    let size = size.max(MIN);",
                ),
            )
            .band(false, false)
            .when(self.crossing, |second| {
                second.crossing("crossing", Pane::Theirs, 1, "    let size = size.max(MIN);")
            });
            div()
                .w(if self.wrap { dp(720.) } else { dp(900.) })
                .py_1()
                .when(!self.wrap, |panes| panes.whitespace_nowrap())
                .font_family(theme.fonts.code.clone())
                .typeset(cx.density().code)
                .text_color(theme.colors.text)
                .child(PaneHeads::new("HEAD", "scale.rs", "feat/min-size"))
                .child(PaneRow::new(
                    side(
                        Pane::Ours,
                        LineKind::Context,
                        Some(1),
                        "fn scale(base: f32) -> f32 {",
                    ),
                    result(LineKind::Context, Some(1), "fn scale(base: f32) -> f32 {"),
                    side(
                        Pane::Theirs,
                        LineKind::Context,
                        Some(1),
                        "fn scale(base: f32) -> f32 {",
                    ),
                ))
                .child(PaneRow::new(
                    PaneGap,
                    PaneGap,
                    side(
                        Pane::Theirs,
                        LineKind::Context,
                        Some(2),
                        "    // Never below MIN.",
                    ),
                ))
                .child(first)
                .child(second)
                .child(
                    PaneRow::new(
                        PaneGap,
                        DiffRow::new(LineKind::Conflict, None, div())
                            .narrow(true)
                            .grow(true),
                        side(Pane::Theirs, LineKind::Added, Some(4), "    size.round()"),
                    )
                    .band(false, true),
                )
                .child(PaneRow::new(
                    side(Pane::Ours, LineKind::Context, Some(4), "}"),
                    result(LineKind::Added, Some(4), "}"),
                    side(Pane::Theirs, LineKind::Context, Some(5), "}"),
                ))
        }
    }

    fn sample(answered: Option<Answer>, crossing: bool, wrap: bool) -> AnyElement {
        Sample {
            answered,
            crossing,
            wrap,
        }
        .into_any_element()
    }

    vec![
        mock::Mock::component("conflict_panes", "gallery", || {
            crate::Gallery::new("Conflict panes")
                .section(
                    "A conflict lined up with each side",
                    [("Both sides waiting", sample(None, false, false))],
                )
                .section(
                    "Once a side has its answer",
                    [
                        (
                            "Ours accepted",
                            sample(Some(Answer::Accepted), false, false),
                        ),
                        ("Theirs crossing into the result", sample(None, true, false)),
                    ],
                )
                .section(
                    "Lines that wrap",
                    [(
                        "A row is as tall as its tallest line, shaded under the shorter ones",
                        sample(None, false, true),
                    )],
                )
                .into_any_element()
        })
        .size(1000., 1200.),
    ]
}
