//! The rows that frame a conflict among a diff's lines: a label over each side, and the edges
//! around them. The name a side goes by is its own part, for wherever else a side is named.

use gpui::{
    Animation, AnyElement, App, Div, ElementId, FontWeight, Hsla, SharedString, Window, div,
    ease_out_quint, prelude::*,
};
use theme::{ActiveTheme, ColorRole, Dp, Typeset, dp};

use crate::{
    Animate, Answer,
    answer_buttons::{TURN, answer_fill, answer_hue},
    diff::{edge_bar, number_column},
    transition::{mix, transition},
};

/// Whose side of a conflict something is, then what Git calls it: `Ours` and `HEAD`, say.
#[derive(IntoElement)]
pub struct SideName {
    side: SharedString,
    name: SharedString,
    color: ColorRole,
}

impl SideName {
    /// The side in the hue of a conflict.
    pub fn new(side: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            side: side.into(),
            name: name.into(),
            color: |colors| colors.diff_modified,
        }
    }

    /// Picks the color role of the side, for one that isn't a side to take.
    pub fn color(mut self, color: ColorRole) -> Self {
        self.color = color;
        self
    }
}

impl RenderOnce for SideName {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .font_family(theme.fonts.ui.clone())
            .typeset(cx.density().small)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color((self.color)(colors))
                    .child(self.side),
            )
            .child(
                div()
                    .font_family(theme.fonts.code.clone())
                    .text_color(colors.text_muted)
                    .child(self.name),
            )
    }
}

/// The label over one side of a conflict, which stands where Git's marker line for it is: whose
/// side it is, what Git calls it, then whatever answers for it. The frame around the conflict
/// runs along its top.
#[derive(IntoElement)]
pub struct SideLabel {
    side: SharedString,
    name: SharedString,
    edge: ConflictEdge,
    muted: bool,
    trailing: Option<AnyElement>,
}

impl SideLabel {
    pub fn new(
        side: impl Into<SharedString>,
        name: impl Into<SharedString>,
        edge: ConflictEdge,
    ) -> Self {
        Self {
            side: side.into(),
            name: name.into(),
            edge,
            muted: false,
            trailing: None,
        }
    }

    /// Draws the side's name without the frame's hue, for a side that's only there to read.
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// Follows the names, such as the side's answer buttons.
    pub fn trailing(mut self, trailing: impl IntoElement) -> Self {
        self.trailing = Some(trailing.into_any_element());
        self
    }
}

impl RenderOnce for SideLabel {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let answer = self.edge.answer;
        let name = SideName::new(self.side, self.name).color(match answer {
            _ if self.muted => |colors| colors.text_muted,
            None => |colors| colors.diff_modified,
            Some(Answer::Accepted) => |colors| colors.diff_added,
            Some(Answer::Dismissed) => |colors| colors.text_disabled,
        });
        let bar = answer_bar(answer, cx)
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .pl_3()
            .child(div().mr(dp(6.)).child(name))
            .children(self.trailing);
        div()
            .flex()
            .w_full()
            .child(number_column(false))
            .child(edge_bar(Some(answer_hue(answer, colors))))
            .child(bar)
            .relative()
            .child(
                // Over the bar beside the numbers too, so the two meet in a corner.
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .flex()
                    .child(number_column(false))
                    .child(self.edge),
            )
    }
}

/// The bar over the lines of a side with `answer`, or one that waits for it, with room above what
/// it holds for the frame's edge.
pub(crate) fn answer_bar(answer: Option<Answer>, cx: &App) -> Div {
    let theme = cx.theme();
    let density = cx.density();
    div()
        .flex()
        .items_center()
        .gap_2()
        .h(density.row_height)
        .pt(EDGE)
        .bg(answer_fill(answer, &theme.colors))
        .font_family(theme.fonts.ui.clone())
        .typeset(density.small)
        .text_color(theme.colors.text_muted)
}

/// How thick the frame around a conflict is.
pub(crate) const EDGE: Dp = dp(2.);

/// A line of the frame around a conflict, in the hue of the answer it frames.
#[derive(IntoElement)]
pub struct ConflictEdge {
    id: ElementId,
    answer: Option<Answer>,
}

impl ConflictEdge {
    /// `id` lets the hue ease over when `answer` changes.
    pub fn new(id: impl Into<ElementId>, answer: Option<Answer>) -> Self {
        Self {
            id: id.into(),
            answer,
        }
    }
}

impl RenderOnce for ConflictEdge {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let edge = |edge: Div, hue| edge.flex_1().h(EDGE).bg(hue);
        in_hue(self.id, self.answer, edge, window, cx)
    }
}

/// What `draw` makes of an element in the hue for `answer`, which eases over from the last one
/// under `id`.
pub(crate) fn in_hue(
    id: ElementId,
    answer: Option<Answer>,
    draw: impl Fn(Div, Hsla) -> Div + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let hue = answer_hue(answer, &cx.theme().colors);
    let change = transition(&id, hue, window, cx);
    if !change.moved() {
        return draw(div(), hue).into_any_element();
    }
    let turn = Animation::new(TURN).with_easing(ease_out_quint());
    let hue = move |delta| mix(change.from, change.to, delta);
    div()
        .animate(change.animation_id(&id, "hue"), turn, move |it, delta| {
            draw(it, hue(delta))
        })
        .into_any_element()
}

/// The edge under a conflict's last side, where Git's closing marker is.
#[derive(IntoElement)]
pub struct ConflictEnd(ConflictEdge);

impl ConflictEnd {
    pub fn new(edge: ConflictEdge) -> Self {
        Self(edge)
    }
}

impl RenderOnce for ConflictEnd {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .flex()
            .w_full()
            .child(number_column(false))
            .child(self.0)
    }
}

#[cfg(feature = "mocks")]
pub(crate) fn mocks() -> Vec<mock::Mock> {
    use crate::{AnswerButtons, IconName, LineKind, diff::Sample};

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
        .size(800., 960.),
    ]
}
