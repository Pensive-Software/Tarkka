//! What stands in for the lines of a file that can't be read yet.

use components::{Button, ButtonStyle, DiffRow, FadeText, IconName, LineKind, Tone};
use gpui::{AnyElement, Context, Window, div, prelude::*};
use model::Desktop;
use theme::{ActiveTheme, Density, Dp, IconSize, Typeset, dp};

use super::{ReadingEvent, ReadingView, file_id, lines::NoLines};
use crate::view_callback;

/// Under this much of the page, its button goes on a line of its own.
pub(super) const ONE_LINE: Dp = dp(370.);

/// Leaves room around its button.
pub(super) fn height(density: &Density, two_lines: bool) -> Dp {
    let lines = if two_lines { 2. } else { 1. };
    density.row_height * lines + dp(24.)
}

impl ReadingView {
    /// `why` says why `file` has no lines. `None` when nothing blocks it.
    pub(super) fn blocked_row(
        &self,
        file: usize,
        why: NoLines,
        current: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let read = &self.files[file].file;
        let path = read.change.path.clone();
        let button = |label| {
            Button::new((file_id(&read.change.path), "unblock"), label)
                .style(ButtonStyle::Outline)
                .small()
        };
        let (tone, button) = match why {
            NoLines::Failed => {
                let button = button("Try again")
                    .icon(IconName::RefreshCw)
                    .on_click(view_callback(cx, |this: &mut Self, _, cx| {
                        this.try_again(cx)
                    }));
                (Tone::Error, self.retry.shown_on(button))
            }
            NoLines::Conflicts(_) => {
                let button = button("Resolve")
                    .on_click(view_callback(cx, move |_: &mut Self, _, cx| {
                        cx.emit(ReadingEvent::ResolvePicked(path.clone()))
                    }));
                (Tone::Warning, button)
            }
            _ => return None,
        };
        let two_lines = self.is_under(ONE_LINE, window);
        let theme = cx.theme();
        let density = cx.density();
        let detail = read.failed.as_ref().map(|why| {
            let why = Desktop::global(cx).shown_in(&why.to_string());
            div()
                .min_w_0()
                .text_color(theme.colors.text_faint)
                .child(FadeText::new(why, |colors| colors.surface_app))
        });
        let line = div()
            .flex()
            .items_center()
            .gap_2p5()
            .min_w_0()
            .max_w_full()
            .children(tone.icon(IconSize::Medium, &theme.colors))
            .child(
                // What went wrong gives way first, when it's there.
                div()
                    .when_else(detail.is_some(), Styled::flex_none, Styled::min_w_0)
                    .child(FadeText::new(why.sentence(), |colors| colors.surface_app)),
            )
            .children(detail);
        let row = div()
            .flex()
            .gap_2p5()
            .h(height(density, two_lines))
            .map(|row| match two_lines {
                true => row.flex_col().items_start().justify_center(),
                false => row.items_center().pr(density.row_padding),
            })
            .font_family(theme.fonts.ui.clone())
            .typeset(density.small)
            .text_color(theme.colors.text_strong)
            .child(line)
            .child(div().flex_none().child(button));
        Some(
            DiffRow::new(LineKind::Context, None, row)
                .current(current)
                .into_any_element(),
        )
    }
}
