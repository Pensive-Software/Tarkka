//! The file being settled on the conflict screen: where it is and what it has left over its three
//! panes, with the steps over their bottom.

use std::{path::Path, time::Duration};

use components::{
    Animate as _, Breadcrumb, Button, ButtonStyle, ConfirmButton, ConfirmState, IconName,
    PanelMessage,
};
use gpui::{Animation, AnyElement, Context, SharedString, Window, div, ease_out_quint, prelude::*};
use theme::{ActiveTheme, ColorRole, Dp, Typeset, dp};

use super::{
    ConflictScreen,
    file::{ConflictFile, Contents, Left},
};
use crate::{editor::ConflictStep, project::wording::Wording, read_error, view_callback};

/// How far a file's panes come in from on a step to another file, and how long they take.
const TURN: Dp = dp(28.);
const TURNS: Duration = Duration::from_millis(140);

impl ConflictScreen {
    pub(super) fn shown_file(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let file = self.round.shown_file();
        let header = file.map(|file| self.file_header(file, cx).into_any_element());
        let panes = file.map(|file| {
            let panes = div()
                .relative()
                .size_full()
                .child(self.panes(file, window, cx));
            let Some((way, turns)) = self.round.turned else {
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
        let resolve = match left {
            Some(Left::Missing) => Some((IconName::Trash2, "Delete it")),
            Some(Left::Marking | Left::Own) => Some((IconName::Check, "Mark resolved")),
            _ => None,
        };
        let resolve =
            resolve.map(|(icon, label)| button("mark-resolved", icon, label, Self::mark_resolved));
        let resolve_anyway = match left {
            Some(Left::Markers(markers)) => Some(self.resolve_anyway(&file.path, markers, cx)),
            _ => None,
        };
        let starts_over = file.text().is_some_and(|text| text.starts_over(cx));
        let start_over = starts_over.then(|| {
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
            .children(resolve_anyway)
    }

    /// Markers left behind may be lines of the file's own, so it asks before leaving them in.
    fn resolve_anyway(&self, path: &Path, markers: usize, cx: &Context<Self>) -> ConfirmButton {
        let path = path.to_path_buf();
        // An edit that changes how many there are takes the question back.
        let state = match self.round.leaving_markers == Some(markers) {
            true => ConfirmState::Armed,
            false => ConfirmState::Idle,
        };
        ConfirmButton::new("resolve-anyway", IconName::Check, "Mark resolved anyway?")
            .label("Mark resolved")
            .icon_color(|colors| colors.text)
            .bordered()
            .state(state)
            .on_arm(view_callback(cx, move |this: &mut Self, _, cx| {
                this.round.leaving_markers = Some(markers);
                cx.notify();
            }))
            .on_confirm(view_callback(cx, move |this: &mut Self, _, cx| {
                this.disarm_resolve(cx);
                this.mark_resolved(&path, cx)
            }))
            .on_disarm(view_callback(cx, |this: &mut Self, _, cx| {
                this.disarm_resolve(cx);
            }))
    }

    fn panes(&self, file: &ConflictFile, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        match &file.contents {
            Contents::Unread | Contents::Reading => div().into_any_element(),
            Contents::Failed(why) => {
                let title = format!("Couldn't open {}", file.label(&self.round.files));
                let id = "conflict-file-problem";
                let problem = read_error::problem(id, title, why, cx).on_retry(view_callback(
                    cx,
                    |this: &mut Self, window, cx| {
                        let shown = this.round.shown;
                        this.round.files[shown].contents = Contents::Unread;
                        this.show_file(shown, cx);
                        this.read_files(window, cx);
                    },
                ));
                PanelMessage::problem("conflict-file-message", problem).into_any_element()
            }
            Contents::Binary(binary) => self.binary_panes(file, binary, window, cx),
            Contents::Text(text) if text.is_missing(cx) => {
                let changes = self.worktree.changes(cx);
                let settled = file.is_settled(&self.worktree, cx);
                let says = Wording::of(&changes)
                    .filter(|_| settled)
                    .map_or("Something outside Tarkka deleted this file.", |it| {
                        it.deleted
                    });
                div()
                    .debug_selector(|| format!("conflict-file:{says}"))
                    .p_6()
                    .text_center()
                    .typeset(cx.density().small)
                    .text_color(cx.theme().colors.text_faint)
                    .child(says)
                    .into_any_element()
            }
            Contents::Text(text) => text.editor.clone().into_any_element(),
        }
    }
}

type Does = fn(&mut ConflictScreen, &Path, &mut Context<ConflictScreen>);

fn state(left: &Left) -> (SharedString, ColorRole) {
    let says = match left {
        Left::Nothing => return ("Settled".into(), |colors| colors.diff_added),
        Left::Saving => return ("No conflicts left".into(), |colors| colors.text_muted),
        Left::Marking => "No conflicts left".into(),
        Left::Missing => "Not on disk".into(),
        Left::Conflicts(1) | Left::Own => "1 conflict".into(),
        Left::Conflicts(left) => format!("{left} conflicts").into(),
        Left::Markers(1) => "1 marker left".into(),
        Left::Markers(left) => format!("{left} markers left").into(),
    };
    (says, |colors| colors.diff_modified)
}
