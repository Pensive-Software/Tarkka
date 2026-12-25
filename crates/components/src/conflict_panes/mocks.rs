use gpui::{AnyElement, App, ElementId, Window, div, prelude::*};
use theme::{ActiveTheme, Typeset, dp};

use super::{AnswerBar, Pane, PaneGap, PaneHeads, PaneRow, ResultBar};
use crate::{Answer, AnswerButtons, ConflictEdge, DiffRow, IconName, LineKind};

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
                    ResultBar::new(outcome),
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

pub(crate) fn mocks() -> Vec<mock::Mock> {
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
                .section(
                    "Names too long for their panes",
                    [(
                        "Faded where the pane ends",
                        div()
                            .w(dp(720.))
                            .child(PaneHeads::new(
                                "release/2026-winter-stabilization",
                                "conflict_resolution_settings.rs",
                                "feat/minimum-size-for-every-density",
                            ))
                            .into_any_element(),
                    )],
                )
                .into_any_element()
        })
        .size(1000., 1920.),
    ]
}
