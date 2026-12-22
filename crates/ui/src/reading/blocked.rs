//! What stands in for the lines of a file that can't be read yet: why not, and the way past it.

use components::{Button, ButtonStyle, DiffRow, Icon, IconName, LineKind};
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
        let (icon, hue, action, event) = match why {
            NoLines::Failed => (
                IconName::CircleX,
                cx.theme().colors.diff_removed,
                "Try again",
                ReadingEvent::ReadAgain(path),
            ),
            NoLines::Conflicts(_) => (
                IconName::TriangleAlert,
                cx.theme().colors.diff_modified,
                "Resolve",
                ReadingEvent::Open(path),
            ),
            _ => return None,
        };
        let theme = cx.theme();
        let density = cx.density();
        let button = Button::new(("unblock", file), action)
            .style(ButtonStyle::Outline)
            .small()
            .when(why == NoLines::Failed, |button| {
                button.icon(IconName::RefreshCw)
            })
            .on_click(view_callback(cx, move |_: &mut Self, _, cx| {
                cx.emit(event.clone())
            }));
        let detail = read.failed.clone().map(|why| {
            div()
                .min_w_0()
                .truncate()
                .text_color(theme.colors.text_faint)
                .child(why)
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
            .child(Icon::new(icon).size(IconSize::Medium).color(hue))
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
