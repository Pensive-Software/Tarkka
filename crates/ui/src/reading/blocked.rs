//! What stands in for the lines of a file that can't be read yet: why not, and the way past it.

use components::{Button, ButtonStyle, DiffRow, FadeText, IconName, LineKind, Tone};
use gpui::{AnyElement, Context, div, prelude::*};
use theme::{ActiveTheme, Density, Dp, IconSize, Typeset, dp};

use super::{ReadingEvent, ReadingView, lines::NoLines};
use crate::view_callback;

/// How tall it is, with room around its button.
pub(super) fn height(density: &Density) -> Dp {
    density.row_height + dp(24.)
}

impl ReadingView {
    /// The row under `file`'s title, which is `why` it has no lines, or `None` when nothing
    /// blocks it.
    pub(super) fn blocked_row(
        &self,
        file: usize,
        why: NoLines,
        current: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let read = &self.files[file].file;
        let path = read.change.path.clone();
        let button = |label| {
            Button::new(("unblock", file), label)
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
                        cx.emit(ReadingEvent::Open(path.clone()))
                    }));
                (Tone::Warning, button)
            }
            _ => return None,
        };
        let theme = cx.theme();
        let density = cx.density();
        let detail = read.failed.clone().map(|why| {
            div()
                .min_w_0()
                .text_color(theme.colors.text_faint)
                .child(FadeText::new(why, |colors| colors.surface_app))
        });
        let row = div()
            .flex()
            .items_center()
            .gap_2p5()
            .h(height(density))
            .pr(density.row_padding)
            .font_family(theme.fonts.ui.clone())
            .typeset(density.small)
            .text_color(theme.colors.text_strong)
            .children(tone.icon(IconSize::Medium, &theme.colors))
            .child(div().flex_none().child(why.sentence()))
            .children(detail)
            .child(button);
        Some(
            DiffRow::new(LineKind::Context, None, row)
                .current(current)
                .into_any_element(),
        )
    }
}
