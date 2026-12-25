//! The file being settled on the conflict screen: where it is and what it has left over its three
//! panes, with the steps over their bottom.

use std::{path::Path, time::Duration};

use components::{Animate as _, Breadcrumb, Button, ButtonStyle, IconName, PanelMessage};
use gpui::{Animation, AnyElement, Context, SharedString, Window, div, ease_out_quint, prelude::*};
use model::{Load, Opened};
use theme::{ActiveTheme, ColorRole, Dp, Typeset, dp};

use super::{
    ConflictScreen,
    binary_file::BinaryFile,
    file::{ConflictFile, Left},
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
            let panes = div()
                .relative()
                .size_full()
                .child(self.panes(file, window, cx));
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
        let left = file.left(&self.worktree, cx);
        let state = left.as_ref().map(state).map(|(says, color)| {
            div()
                .debug_selector(|| format!("conflict-file:{says}"))
                .text_color(color(colors))
                .child(says)
        });
        let button = |id: &'static str, icon, label: &'static str, does: Does| {
            let path = file.path.clone();
            Button::new(id, label)
                .icon(icon)
                .style(ButtonStyle::Outline)
                .small()
                .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                    does(this, &path, cx)
                }))
        };
        // Someone's own picture settles the conflict as well as either side does.
        let own = file.binary.as_ref().is_some_and(BinaryFile::is_own);
        let resolve = match left {
            Some(Left::Missing) => Some((IconName::Trash2, "Delete it")),
            Some(Left::Marking) => Some((IconName::Check, "Mark resolved")),
            Some(Left::Conflicts(_)) if own => Some((IconName::Check, "Mark resolved")),
            _ => None,
        };
        let resolve =
            resolve.map(|(icon, label)| button("mark-resolved", icon, label, Self::mark_resolved));
        let start_over = file.starts_over(cx).then(|| {
            button(
                "start-over",
                IconName::Undo2,
                "Start over",
                Self::start_over,
            )
        });
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_x_3()
            .gap_y_1()
            .min_h(density.row_height + dp(8.))
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(colors.border_subtle)
            .typeset(density.small)
            .child(Breadcrumb::new(crumbs).fade_start(|colors| colors.surface_app))
            .children(state)
            .children(start_over)
            .children(resolve)
    }

    fn panes(&self, file: &ConflictFile, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(binary) = &file.binary {
            return self.binary_panes(file, binary, window, cx);
        }
        match &file.opened {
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
            Some(Load::Ready(Opened::Document(_))) if file.is_missing(cx) => {
                let rebasing = self.worktree.changes(cx).rebasing().is_some();
                let says = match file.is_settled(&self.worktree, cx) {
                    true if rebasing => "Deleted in this commit",
                    true => "Deleted in this merge",
                    false => "Something outside Tarkka deleted this file.",
                };
                div()
                    .debug_selector(|| format!("conflict-file:{says}"))
                    .p_6()
                    .text_center()
                    .typeset(cx.density().small)
                    .text_color(cx.theme().colors.text_faint)
                    .child(says)
                    .into_any_element()
            }
            Some(Load::Ready(Opened::Document(_))) => file.editor.clone().into_any_element(),
            Some(Load::Ready(Opened::Binary) | Load::Loading) | None => div().into_any_element(),
        }
    }
}

/// What a button in the header does to the file that shows.
type Does = fn(&mut ConflictScreen, &Path, &mut Context<ConflictScreen>);

/// What a file has left, and the color that goes with it.
fn state(left: &Left) -> (SharedString, ColorRole) {
    let says = match left {
        Left::Nothing => return ("Settled".into(), |colors| colors.diff_added),
        Left::Saving => return ("No conflicts left".into(), |colors| colors.text_muted),
        Left::Marking => "No conflicts left".into(),
        Left::Missing => "Not on disk".into(),
        Left::Conflicts(1) => "1 conflict".into(),
        Left::Conflicts(left) => format!("{left} conflicts").into(),
        Left::Markers(1) => "1 marker left".into(),
        Left::Markers(left) => format!("{left} markers left").into(),
    };
    (says, |colors| colors.diff_modified)
}
