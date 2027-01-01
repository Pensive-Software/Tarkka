//! What the title bar says while the conflict screen shows: the way back to the project, what's
//! being merged into what, rebased onto what or brought back, and Abort or Keep stash.

use components::{
    Button, ButtonStyle, ClosingKbd, ConfirmButton, ConfirmState, Icon, IconName, fade_cut,
};
use gpui::{Context, SharedString, Window, div, prelude::*};
use theme::{ActiveTheme, Dp, HAIRLINE, IconSize, Typeset, dp};

use super::{ConflictScreen, Leave, ScreenEvent, finishing::Ending};
use crate::{
    project::wording::{Wording, title},
    shortcut::shortcut,
    view_callback,
};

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
        let back = view_callback(cx, |_: &mut Self, _, cx| cx.emit(ScreenEvent::Left));
        let hovered = colors.surface_hover;
        let keys = shortcut(&Leave, cx)
            .map(|keys| ClosingKbd::new("leave-keys", keys).closed(self.is_typing(window, cx)));
        let back = div()
            .id("leave-conflicts")
            .debug_selector(|| "leave-conflicts".into())
            // The title bar under it moves the window.
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .h(density.title_button_height)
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
        let changes = self.worktree.changes(cx);
        let head = self.worktree.head(cx);
        let branch = head.and_then(|head| head.held().cloned());
        let branch = branch.unwrap_or_else(|| "HEAD".into());
        let in_progress = changes.in_progress.as_ref().zip(Wording::of(&changes));
        let doing = in_progress.map(|(in_progress, wording)| {
            let [doing, from, to, onto] = title(in_progress, branch);
            let says = format!("{doing} {from} {to} {onto}");
            div()
                .debug_selector(|| format!("conflict-title:{says}"))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap_1p5()
                .child(
                    Icon::new(wording.icon)
                        .size(IconSize::Medium)
                        .color(colors.diff_modified),
                )
                .child(doing)
                .child(named(from))
                .child(to)
                .child(named(onto))
                .child(fade_cut(|colors| colors.surface_panel, cx))
        });
        div()
            .flex()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .mr_3()
            .gap_3()
            .typeset(density.body)
            .text_color(colors.text)
            .child(back)
            .child(div().flex_none().w(HAIRLINE).h(dp(16.)).bg(colors.border))
            .children(doing)
    }

    /// The other way to end it than its last step: Abort, or keeping the stash that Done drops,
    /// once it can be done.
    pub fn way_out(
        &self,
        corner_radius: Option<Dp>,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let button = match self.abort_button(cx) {
            Some(abort) => abort.corner_radius(corner_radius).into_any_element(),
            None => {
                let keep = self.keep_stash_button(cx)?;
                keep.corner_radius(corner_radius).into_any_element()
            }
        };
        // The title bar under it moves the window.
        let way_out = div().occlude().child(button);
        // On macOS the title bar leaves this room itself.
        Some(way_out.when(!cfg!(target_os = "macos"), |way_out| way_out.mr_1()))
    }

    fn keep_stash_button(&self, cx: &mut Context<Self>) -> Option<Button> {
        self.worktree.state.read(cx).popped()?;
        let settled = self.worktree.changes(cx).is_settled();
        settled.then(|| {
            Button::new("keep-stash", "Keep stash")
                .icon(IconName::Archive)
                .style(ButtonStyle::Outline)
                .small()
                .disabled(!self.can_commit(cx))
                .on_click(view_callback(cx, |this: &mut Self, window, cx| {
                    this.save_then(ScreenEvent::KeepStashWanted, window, cx)
                }))
        })
    }

    /// `None` when there's nothing for Git to put back.
    fn abort_button(&self, cx: &mut Context<Self>) -> Option<ConfirmButton> {
        let name = self.worktree.state.read(cx).abortable()?;
        let question = match self.has_answers(cx) {
            true => "Abort and lose your answers?".to_owned(),
            false => format!("Abort {name}?"),
        };
        let state = match self.round.ending {
            _ if self.is_aborting(cx) => ConfirmState::Running("Aborting…".into()),
            Ending::AbortArmed => ConfirmState::Armed,
            _ => ConfirmState::Idle,
        };
        let button = ConfirmButton::new("abort-conflicts", IconName::Undo2, question)
            .label(format!("Abort {name}"))
            .icon_color(|colors| colors.diff_removed)
            .bordered()
            .state(state)
            .on_arm(view_callback(cx, |this: &mut Self, _, cx| {
                this.arm_abort(cx)
            }))
            .on_confirm(view_callback(cx, |this: &mut Self, _, cx| this.abort(cx)))
            .on_disarm(view_callback(cx, |this: &mut Self, _, cx| {
                this.disarm_abort(cx);
            }));
        Some(button)
    }
}
