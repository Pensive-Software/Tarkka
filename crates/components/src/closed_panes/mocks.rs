//! The closed panes in the component gallery, on a sample conflict.

use gpui::{App, ListAlignment, ListState, Pixels, Window, div, list, prelude::*};
use theme::{ActiveTheme, Typeset, dp};

use super::{ClosedConflict, ClosedPanes, ClosedPanesState, RESULT};
use crate::{Answer, AnswerBar, AnswerButtons, DiffRow, IconName, LineKind, Pane};

/// What each pane has on the rows of a conflict, under its bar.
const OURS: [(LineKind, Option<usize>, &str); 2] = [
    (LineKind::Removed, None, "    size"),
    (LineKind::Added, Some(2), "    size.round()"),
];
const THEIRS: [(LineKind, Option<usize>, &str); 3] = [
    (LineKind::Removed, None, "    size"),
    (LineKind::Added, Some(2), "    let size = size.max(MIN);"),
    (LineKind::Added, Some(3), "    size.round()"),
];

/// A conflict in the closed panes, once ours has its answer, and whether a step went to it.
#[derive(IntoElement)]
struct Sample(&'static str, Option<Answer>, bool);

impl RenderOnce for Sample {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Sample(name, ours, current) = self;
        let kept = window.use_keyed_state(name, cx, |_, _| {
            let list = ListState::new(6, ListAlignment::Top, Pixels::ZERO);
            (list, ClosedPanesState::default())
        });
        let (panes, state) = kept.read(cx).clone();
        let taken = ours == Some(Answer::Accepted);
        let cell = move |row: usize, pane: usize| {
            let line = |(kind, number, text)| DiffRow::new(kind, number, text).narrow(true);
            let plain = |number, text| Some(line((LineKind::Context, number, text)));
            let line = match (row, pane) {
                (0, _) => plain(Some(1), "fn scale(base: f32) -> f32 {"),
                (1, RESULT) => None,
                (1, _) => {
                    let (pane, answer, arrow) = match pane {
                        0 => (Pane::Ours, ours, IconName::ChevronsRight),
                        _ => (Pane::Theirs, None, IconName::ChevronsLeft),
                    };
                    let buttons = AnswerButtons::new(format!("{name}-{pane:?}"), arrow);
                    let bar = AnswerBar::new(pane, answer, buttons);
                    return Some(bar.into_any_element());
                }
                (2, RESULT) if taken => plain(None, "    size.round()"),
                (5, _) => plain(Some(3), "}"),
                (_, 0) => OURS.get(row - 2).copied().map(line),
                (_, 2) => THEIRS.get(row - 2).copied().map(line),
                _ => None,
            };
            line.map(IntoElement::into_any_element)
        };
        let conflict = ClosedConflict {
            rows: 1..5,
            lines: [OURS.len(), usize::from(taken), THEIRS.len()],
            result_bar: false,
            answers: [ours, None, None],
        };
        let rows = list(panes.clone(), move |row, _, _| {
            ClosedPanes::measured_row([0, 1, 2].map(|pane| cell(row, pane))).into_any_element()
        });
        let theme = cx.theme();
        div()
            .relative()
            .w(dp(900.))
            .h(dp(190.))
            .whitespace_nowrap()
            .font_family(theme.fonts.code.clone())
            .typeset(cx.density().code)
            .text_color(theme.colors.text)
            .child(rows.size_full())
            .child(
                ClosedPanes::new(panes, state, vec![conflict], move |row, pane, _, _| {
                    cell(row, pane)
                })
                .current(current.then_some(0)),
            )
    }
}

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("closed_panes", "gallery", || {
            crate::Gallery::new("Closed panes")
                .section(
                    "A conflict whose result is as tall as what went in",
                    [
                        (
                            "Nothing yet",
                            Sample("waiting", None, false).into_any_element(),
                        ),
                        (
                            "Ours",
                            Sample("taken", Some(Answer::Accepted), false).into_any_element(),
                        ),
                        (
                            "Stepped to",
                            Sample("current", None, true).into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(1000., 860.),
    ]
}
