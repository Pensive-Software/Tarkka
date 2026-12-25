//! The card over the timeline while a merge or a rebase that stopped on conflicts is left to
//! finish: how many of its files are settled, and the way to the screen that settles them.

use components::{Button, ButtonStyle, FadeText, Icon, fade_cut};
use gpui::{Context, div, prelude::*};
use model::{Changes, InProgress};
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{ChangesEvent, ChangesPanel};
use crate::project::wording::Wording;

impl ChangesPanel {
    pub(super) fn conflict_card(
        &self,
        unfinished: &InProgress,
        changes: &Changes,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (colors, density) = (&theme.colors, cx.density());
        let all = unfinished.conflicted().len();
        let settled = all - changes.conflicted_count().min(all);
        let done = settled == all;
        let (hue, outline, hovered) = match done {
            true => (
                colors.diff_added,
                colors.success_outline,
                colors.diff_added_line,
            ),
            false => (
                colors.diff_modified,
                colors.warning_outline,
                colors.conflict_fill,
            ),
        };
        let (says, action) = match settled {
            _ if done => ("All settled".to_owned(), "Review"),
            0 => (format!("0 of {all} settled"), "Resolve"),
            settled => (format!("{settled} of {all} settled"), "Continue"),
        };
        let wording = Wording::of(unfinished);
        let small = |says: String| {
            div()
                .debug_selector(|| format!("conflict-card-line:{says}"))
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(FadeText::new(says, |colors| colors.surface_raised))
        };
        div()
            .id("conflict-card")
            .debug_selector(|| format!("conflict-card:{says}"))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .mx_2()
            .mt_2()
            .px_2()
            .py_1p5()
            .rounded(density.radius_md)
            .border_1()
            .border_color(outline)
            .bg(colors.surface_raised)
            .hover(move |card| card.bg(hovered))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ChangesEvent::ResolvePicked(None))))
            .child(Icon::new(wording.icon).size(IconSize::Medium).color(hue))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div().flex().overflow_hidden().child(
                            div()
                                .relative()
                                .flex()
                                .flex_none()
                                .gap_1p5()
                                .typeset(density.body)
                                .text_color(hue)
                                .child(wording.doing)
                                .child(
                                    div()
                                        .font_family(theme.fonts.code.clone())
                                        .text_color(colors.text_strong)
                                        .child(wording.name),
                                )
                                .child(fade_cut(|colors| colors.surface_raised, cx)),
                        ),
                    )
                    .children(wording.stopped.map(|[place, _]| small(place)))
                    .child(small(says)),
            )
            .child(
                div().ml(dp(4.)).child(
                    Button::new("resolve", action)
                        .style(ButtonStyle::Outline)
                        .small(),
                ),
            )
    }
}
