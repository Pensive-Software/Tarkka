//! What the title bar says while the conflict screen shows: the way back to the project, and what's
//! being merged into what.

use components::{ClosingKbd, Icon, IconName};
use gpui::{Context, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, HAIRLINE, IconSize, Typeset, dp};

use super::{ConflictScreen, Leave, Left, file::places};
use crate::{shortcut::shortcut, view_callback};

impl ConflictScreen {
    pub fn title(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let (colors, density) = (&theme.colors, cx.density());
        let code = theme.fonts.code.clone();
        let named = |name: SharedString| {
            div()
                .font_family(code.clone())
                .text_color(colors.text_strong)
                .child(name)
        };
        let back = view_callback(cx, |_: &mut Self, _, cx| cx.emit(Left));
        let hovered = colors.surface_hover;
        let keys = shortcut(&Leave, cx)
            .map(|keys| ClosingKbd::new("leave-keys", keys).closed(self.is_typing(window, cx)));
        let back = div()
            .id("leave-conflicts")
            .debug_selector(|| "leave-conflicts".into())
            // The title bar under it moves the window.
            .occlude()
            .flex()
            .items_center()
            .h(dp(28.))
            .px_2()
            .rounded(density.radius_md)
            .text_color(colors.text_muted)
            .hover(move |back| back.bg(hovered))
            .on_click(move |_, window, cx| back(window, cx))
            .child(
                div().mr_1p5().child(
                    Icon::new(IconName::ArrowLeft)
                        .size(IconSize::Medium)
                        .color(colors.text_muted),
                ),
            )
            .child("Changes")
            .children(keys);
        let merging = places(&self.worktree, cx).map(|[ours, theirs]| {
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap_1p5()
                .child(
                    Icon::new(IconName::GitMerge)
                        .size(IconSize::Medium)
                        .color(colors.diff_modified),
                )
                .child("Merging")
                .child(named(theirs))
                .child("into")
                .child(named(ours))
        });
        div()
            .flex()
            .items_center()
            .min_w_0()
            .gap_3()
            .typeset(density.body)
            .text_color(colors.text)
            .child(back)
            .child(div().w(HAIRLINE).h(dp(16.)).bg(colors.border))
            .children(merging)
    }
}
