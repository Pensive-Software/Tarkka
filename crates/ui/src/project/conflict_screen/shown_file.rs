//! The file being settled on the conflict screen: where it is and what it has left over its three
//! panes, with the steps over their bottom.

use std::time::Duration;

use components::{Animate as _, Breadcrumb, Button, ButtonStyle, IconName, PanelMessage};
use gpui::{Animation, AnyElement, Context, SharedString, Window, div, ease_out_quint, prelude::*};
use model::{ConflictSide, Load, Opened};
use theme::{ActiveTheme, ColorRole, Dp, Typeset, dp};

use super::{
    ConflictScreen,
    file::{ConflictFile, places},
};
use crate::{editor::ConflictStep, view_callback};

/// How far a file's panes come in from on a step to another file, and how long they take.
const TURN: Dp = dp(28.);
const TURNS: Duration = Duration::from_millis(140);

impl ConflictScreen {
    pub(super) fn shown_file(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let file = self.files.get(self.shown);
        let header = file.map(|file| self.file_header(file, cx).into_any_element());
        let panes = file.map(|file| {
            let panes = div().relative().size_full().child(self.panes(file, cx));
            let Some((way, turns)) = self.turned else {
                return panes.into_any_element();
            };
            let from = match way {
                ConflictStep::Next => TURN,
                ConflictStep::Previous => -TURN,
            };
            let turn = Animation::new(TURNS).with_easing(ease_out_quint());
            panes
                .animate(("turn", turns), turn, move |panes, delta| {
                    panes.left(from * (1. - delta)).opacity(delta)
                })
                .into_any_element()
        });
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .children(header)
            .child(div().flex_1().min_h_0().overflow_hidden().children(panes))
            .child(self.step_bar(window, cx))
    }

    /// Its folders and name, then what it has left.
    fn file_header(&self, file: &ConflictFile, cx: &Context<Self>) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        let density = cx.density();
        let parts = file
            .path
            .iter()
            .map(|part| part.to_string_lossy().into_owned());
        let parts: Vec<_> = parts.collect();
        let last = parts.len().saturating_sub(1);
        let crumbs = parts.into_iter().enumerate().map(move |(nth, part)| {
            let color = match nth == last {
                true => colors.text_strong,
                false => colors.text_faint,
            };
            div().text_color(color).child(part)
        });
        let state = self.state(file, cx).map(|(says, color)| {
            div()
                .debug_selector(|| format!("conflict-file:{says}"))
                .text_color(color(colors))
                .child(says)
        });
        let resolvable = !file.is_settled(&self.worktree, cx)
            && file.nothing_to_answer(cx)
            && file.editor.read(cx).stray_marker_count() == 0;
        let path = file.path.clone();
        let resolve = resolvable.then(|| {
            Button::new("mark-resolved", "Mark resolved")
                .icon(IconName::Check)
                .style(ButtonStyle::Outline)
                .small()
                .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                    this.mark_resolved(&path, cx)
                }))
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(density.row_height + dp(8.))
            .px_3()
            .border_b_1()
            .border_color(colors.border_subtle)
            .typeset(density.small)
            .child(Breadcrumb::new(crumbs))
            .children(state)
            .children(resolve)
    }

    /// What `file` has left, and the color that goes with it. None until it's read.
    fn state(&self, file: &ConflictFile, cx: &Context<Self>) -> Option<(SharedString, ColorRole)> {
        let settled = file.is_settled(&self.worktree, cx);
        if settled {
            return Some(("Settled".into(), |colors| colors.diff_added));
        }
        file.opened.as_ref()?.ready()?;
        if let Some(deleted) = file.deleted_side(cx)
            && let Some([ours, theirs]) = places(&self.worktree, cx)
        {
            let (kept, gone) = match deleted {
                ConflictSide::Ours => (theirs, ours),
                _ => (ours, theirs),
            };
            let says = format!("Changed on {kept}, deleted on {gone}");
            return Some((says.into(), |colors| colors.diff_modified));
        }
        let is_text = file.editor.read(cx).document().is_some();
        if is_text && file.nothing_to_answer(cx) {
            let says = match file.editor.read(cx).stray_marker_count() {
                0 => "No conflicts left".into(),
                1 => "1 marker left".into(),
                left => format!("{left} markers left").into(),
            };
            return Some((says, |colors| colors.diff_modified));
        }
        let answered = file.answered(settled, cx);
        Some(
            match answered.iter().filter(|answered| !**answered).count() {
                0 => ("No conflicts left".into(), |colors| colors.text_muted),
                1 => ("1 conflict".into(), |colors| colors.diff_modified),
                left => (format!("{left} conflicts").into(), |colors| {
                    colors.diff_modified
                }),
            },
        )
    }

    fn panes(&self, file: &ConflictFile, cx: &mut Context<Self>) -> AnyElement {
        match &file.opened {
            Some(Load::Ready(Opened::Binary)) => div()
                .p_3()
                .typeset(cx.density().small)
                .text_color(cx.theme().colors.text_faint)
                .child("Binary file")
                .into_any_element(),
            Some(Load::Failed(why)) => {
                let title = format!("Couldn't open {}", file.label(&self.files));
                PanelMessage::failed("conflict-file-message", title, why.clone())
                    .on_retry(view_callback(cx, |this: &mut Self, _, cx| {
                        let shown = this.shown;
                        this.files[shown].opened = None;
                        this.show_file(shown, cx);
                        this.read_files(cx);
                    }))
                    .into_any_element()
            }
            Some(Load::Ready(Opened::Document(_))) => file.editor.clone().into_any_element(),
            Some(Load::Loading) | None => div().into_any_element(),
        }
    }
}
