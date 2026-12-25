use gpui::{AnyElement, div, prelude::*};
use theme::dp;

use super::{ConflictEdge, ConflictEnd, CurrentRow, SideLabel};
use crate::{Answer, AnswerButtons, IconName, LineKind, diff::Sample};

/// A conflict with the `answers` ours and theirs have, and the diff3 style's base when `base`
/// says to show it.
fn conflict(answers: [Option<Answer>; 2], base: bool) -> AnyElement {
    let [ours, theirs] = answers;
    let label = |id: &'static str, side: &'static str, name: &'static str, answer, arrow| {
        SideLabel::new(side, name, ConflictEdge::new(id, answer))
            .trailing(AnswerButtons::new(side, arrow).answer(answer))
    };
    let line = |kind, number, text| Sample(kind, number, text, None);
    let base = base.then(|| {
        [
            SideLabel::new("Base", "1d0c7be", ConflictEdge::new("base", None))
                .muted(true)
                .into_any_element(),
            line(LineKind::Context, Some(16), "    size").into_any_element(),
        ]
    });
    let kind = |answer, kind| match answer {
        Some(Answer::Dismissed) => LineKind::Context,
        _ => kind,
    };
    div()
        .w(dp(640.))
        .py_1()
        .whitespace_nowrap()
        .child(line(
            LineKind::Context,
            Some(12),
            "    let size = base * scale;",
        ))
        .child(label("ours", "Ours", "HEAD", ours, IconName::ChevronsRight))
        .child(line(kind(ours, LineKind::Removed), None, "    size"))
        .child(line(
            kind(ours, LineKind::Added),
            Some(14),
            "    size.round()",
        ))
        .children(base.into_iter().flatten())
        .child(label(
            "theirs",
            "Theirs",
            "master",
            theirs,
            IconName::ChevronsLeft,
        ))
        .child(line(
            kind(theirs, LineKind::Added),
            Some(18),
            "    let size = size.max(MIN_FONT);",
        ))
        .child(line(LineKind::Context, Some(19), "    size"))
        .child(ConflictEnd::new(ConflictEdge::new("end", theirs)))
        .child(line(LineKind::Context, Some(21), "}"))
        .into_any_element()
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("conflict_row", "gallery", || {
            let (accepted, dismissed) = (Some(Answer::Accepted), Some(Answer::Dismissed));
            crate::Gallery::new("Conflict rows")
                .section(
                    "A conflict among a diff's lines",
                    [(
                        "Each side waiting, with the diff3 style's base",
                        conflict([None, None], true),
                    )],
                )
                .section(
                    "The one a step went to",
                    [(
                        "Marked down the left of each of its rows",
                        div()
                            .w(dp(640.))
                            .child(CurrentRow::new(
                                SideLabel::new("Ours", "main", ConflictEdge::new("current", None))
                                    .trailing(AnswerButtons::new(
                                        "current-answer",
                                        IconName::ChevronsRight,
                                    )),
                            ))
                            .child(CurrentRow::new(Sample(
                                LineKind::Added,
                                Some(14),
                                "    size.round()",
                                None,
                            )))
                            .into_any_element(),
                    )],
                )
                .section(
                    "A name too long for the bar",
                    [(
                        "Faded, so the arrows stay in reach",
                        div()
                            .w(dp(320.))
                            .child(
                                SideLabel::new(
                                    "Theirs",
                                    "feat/minimum-size-for-every-density",
                                    ConflictEdge::new("long", None),
                                )
                                .trailing(AnswerButtons::new(
                                    "long-answer",
                                    IconName::ChevronsLeft,
                                )),
                            )
                            .into_any_element(),
                    )],
                )
                .section(
                    "Once a side has its answer",
                    [
                        ("Ours accepted", conflict([accepted, None], false)),
                        (
                            "Then theirs dismissed",
                            conflict([accepted, dismissed], false),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(800., 1240.),
    ]
}
