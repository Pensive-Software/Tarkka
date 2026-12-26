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
    fade_cut,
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
            .debug_selector(|| format!("side-name:{} {}", self.side, self.name))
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
        let fill: ColorRole = match answer {
            None => |colors| answer_fill(None, colors),
            Some(Answer::Accepted) => |colors| answer_fill(Some(Answer::Accepted), colors),
            Some(Answer::Dismissed) => |colors| answer_fill(Some(Answer::Dismissed), colors),
        };
        // The bar's fill is see-through, so a name too long for it fades into what's under it and
        // then into the fill.
        let name = div().flex().min_w_0().overflow_hidden().child(
            div()
                .relative()
                .flex()
                .flex_none()
                .child(name)
                .child(fade_cut(|colors| colors.surface_app, cx))
                .child(fade_cut(fill, cx)),
        );
        let bar = answer_bar(answer, cx)
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .pl_3()
            .child(name.mr(dp(6.)))
            .children((self.trailing).map(|trailing| div().flex_none().child(trailing)));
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

/// The mark down the left of the conflict a step went to, as tall as the room it gets.
pub(crate) fn current_mark(cx: &App) -> Div {
    div().w(dp(4.)).h_full().bg(cx.theme().colors.accent_solid)
}

/// A row of the conflict a step went to, with the mark down its left.
#[derive(IntoElement)]
pub struct CurrentRow(AnyElement);

impl CurrentRow {
    pub fn new(row: impl IntoElement) -> Self {
        Self(row.into_any_element())
    }
}

impl RenderOnce for CurrentRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .relative()
            .w_full()
            .child(self.0)
            .child(current_mark(cx).absolute().top_0().left_0())
    }
}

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
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
