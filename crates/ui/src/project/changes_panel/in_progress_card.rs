//! The card over the timeline while something is in progress: how many of the files it stopped on
//! are settled, and the way to the screen that settles them.

use components::{Button, ButtonStyle, DrawnApart as _, FadeText, Icon, fade_cut, text_tooltip};
use gpui::{Context, div, prelude::*};
use model::Changes;
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{ChangesEvent, ChangesPanel};
use crate::project::wording::Wording;

impl ChangesPanel {
    pub(super) fn in_progress_card(
        &self,
        changes: &Changes,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let in_progress = changes.in_progress.as_ref()?;
        let wording = Wording::of(changes)?;
        let theme = cx.theme();
        let (colors, density) = (&theme.colors, cx.density());
        let all = in_progress.conflicted().len();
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
            // It stopped without a conflict, as a merge asked not to commit does.
            _ if all == 0 => (wording.ready.to_owned(), None),
            _ if done => ("All settled".to_owned(), Some("Review")),
            0 => (format!("0 of {all} settled"), Some("Resolve")),
            settled => (format!("{settled} of {all} settled"), Some("Continue")),
        };
        let small = |says: String| {
            div()
                .debug_selector(|| format!("in-progress-card-line:{says}"))
                .typeset(density.small)
                .text_color(colors.text_muted)
                .child(FadeText::new(says, |colors| colors.surface_raised))
        };
        let card = div()
            .id("in-progress-card")
            .debug_selector(|| format!("in-progress-card:{says}"))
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
            .when(action.is_some(), |card| {
                card.hover(move |card| card.bg(hovered))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ChangesEvent::ResolvePicked(None))))
            })
            .child(Icon::new(wording.icon).size(IconSize::Medium).color(hue))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .id("in-progress-title")
                            .debug_selector(|| "in-progress-title".into())
                            // The name may be cut off, all of it in a narrow panel.
                            .with_tooltip(text_tooltip(wording.name.clone()))
                            .flex()
                            .overflow_hidden()
                            .child(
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
                                            .when(wording.names_ref, |name| {
                                                name.font_family(theme.fonts.code.clone())
                                            })
                                            .text_color(colors.text_strong)
                                            .child(wording.name),
                                    )
                                    .child(fade_cut(|colors| colors.surface_raised, cx)),
                            ),
                    )
                    .children(wording.stopped.map(small))
                    .child(small(says)),
            )
            .children(action.map(|action| {
                div().ml(dp(4.)).child(
                    Button::new("resolve", action)
                        .style(ButtonStyle::Outline)
                        .small(),
                )
            }));
        Some(card)
    }
}
