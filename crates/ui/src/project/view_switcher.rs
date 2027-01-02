//! Ctrl Tab: lists what the project showed most recently while Ctrl is held, each Tab going one
//! further back, and shows the selected one once it's let go.

#[cfg(feature = "mocks")]
mod mocks;

use std::{path::Path, rc::Rc};

use components::{Icon, IconName, ListRow};
use gpui::{
    AnyElement, App, Context, ModifiersChangedEvent, ScrollHandle, SharedString, Window, actions,
    div, prelude::*,
};
use model::{FileKey, Source, short_sha};
use theme::{ActiveTheme, Dp, Shadow, Typeset, dp};

#[cfg(feature = "mocks")]
pub(super) use self::mocks::mocks;
use super::{Panel, ProjectView, main_view::tabs::Tab, recent_views::RecentView};
use crate::{
    file_icon::file_icon,
    key_binding,
    popover::{self, Popover, PopoverHost},
    pull_request_icon::pull_request_icon,
    view_callback,
};

actions!(project, [NextView, PreviousView, ShowView, StayHere]);

/// Set while the list is open, over whatever it's open on.
const CONTEXT: &str = "ViewSwitcher";
/// Where Ctrl Tab opens it or moves it along.
const ANYWHERE: &str = "ProjectView || ConflictScreen || ViewSwitcher";

const WIDTH: Dp = dp(520.);
/// Past this, the rows scroll.
const TALLEST: Dp = dp(440.);

/// Ctrl is held while it's open, so its other keys have Ctrl too. Ctrl Esc has an action of its own,
/// since dialogs say which key closes them by what closes a popover.
pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        key_binding("ctrl-tab", NextView, Some(ANYWHERE), cx),
        key_binding("ctrl-shift-tab", PreviousView, Some(ANYWHERE), cx),
        key_binding("ctrl-down", NextView, Some(CONTEXT), cx),
        key_binding("ctrl-up", PreviousView, Some(CONTEXT), cx),
        key_binding("ctrl-enter", ShowView, Some(CONTEXT), cx),
        key_binding("ctrl-escape", StayHere, Some(CONTEXT), cx),
    ]);
}

pub(crate) struct ViewSwitcher {
    /// As they were when it opened, so they keep their order while it's open.
    views: Vec<RecentView>,
    selected: usize,
    scroll: ScrollHandle,
}

#[derive(Clone, Copy)]
enum Step {
    Next,
    Previous,
}

impl ViewSwitcher {
    fn step(&mut self, step: Step) {
        let count = self.views.len();
        self.selected = match step {
            Step::Next => (self.selected + 1) % count,
            Step::Previous => (self.selected + count - 1) % count,
        };
        self.scroll.scroll_to_item(self.selected);
    }
}

impl PopoverHost<ViewSwitcher> for ProjectView {
    fn popover(&mut self) -> &mut Popover<ViewSwitcher> {
        &mut self.switcher
    }
}

impl ProjectView {
    pub(super) fn next_view(&mut self, _: &NextView, window: &mut Window, cx: &mut Context<Self>) {
        self.switch_view(Step::Next, window, cx);
    }

    pub(super) fn previous_view(
        &mut self,
        _: &PreviousView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_view(Step::Previous, window, cx);
    }

    /// Opens on the view shown before this one, or on the oldest for a step back.
    fn switch_view(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(switcher) = self.switcher.key_mut() {
            switcher.step(step);
            return cx.notify();
        }
        let views = self.recent_views(cx);
        if views.is_empty() {
            return;
        }
        let first_shows = self.shown_view(cx).as_ref() == views.first();
        let mut switcher = ViewSwitcher {
            views,
            selected: 0,
            scroll: ScrollHandle::new(),
        };
        // With every tab closed, the first is already the one to go back to.
        if first_shows || matches!(step, Step::Previous) {
            switcher.step(step);
        }
        self.open_popover(switcher, window, cx);
    }

    fn show_view(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = (self.switcher.key()).and_then(|it| it.views.get(index).cloned()) else {
            return;
        };
        PopoverHost::<ViewSwitcher>::close_popover(self, window, cx);
        // It may have gone while the list was open.
        if self.shown_view(cx).as_ref() != Some(&view) && self.can_show(&view, cx) {
            self.go_back_to(&view, window, cx);
        }
    }

    fn show_selected_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(switcher) = self.switcher.key() {
            self.show_view(switcher.selected, window, cx);
        }
    }

    fn follow_ctrl(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.modifiers.control {
            self.show_selected_view(window, cx);
        }
    }

    pub(super) fn view_switcher(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (switcher, opened) = self.switcher.shown()?;
        let rows = switcher.views.iter().enumerate().map(|(index, view)| {
            let selected = index == switcher.selected;
            let (row, name) = self.view_row(index, view, cx);
            let show = Rc::new(view_callback(cx, move |this: &mut Self, window, cx| {
                this.show_view(index, window, cx)
            }));
            let on_mac = show.clone();
            // macOS calls a click with Ctrl held a right click.
            let row = (row.large().selected(selected))
                .on_click(move |_, window, cx| show(window, cx))
                .on_secondary_click(move |_, window, cx| on_mac(window, cx));
            div()
                .flex_none()
                .debug_selector(|| match selected {
                    true => format!("recent-selected:{name}"),
                    false => format!("recent:{name}"),
                })
                .child(row)
        });
        let rows: Vec<_> = rows.collect();
        let theme = cx.theme();
        let (colors, density) = (&theme.colors, cx.density());
        let list = div()
            .id("recent-views")
            .flex()
            .flex_col()
            .min_h_0()
            .max_h(TALLEST)
            .p_1()
            .overflow_y_scroll()
            .track_scroll(&switcher.scroll)
            .children(rows);
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_4()
            .h(density.row_height + dp(8.))
            .px_3()
            .border_t_1()
            .border_color(colors.border_subtle)
            .typeset(density.small)
            .text_color(colors.text_faint)
            .whitespace_nowrap()
            // Escape does too, but Windows and some Linux desktops keep Ctrl Esc for themselves.
            .child("Click outside to cancel")
            .child(div().flex_1())
            .child("Let go of Ctrl to open");
        let panel = div()
            .occlude()
            // For the right button too, which a click with Ctrl held is on macOS.
            .on_mouse_down_out({
                let close = popover::dismiss::<ViewSwitcher, _>(cx);
                move |_, window, cx| close(window, cx)
            })
            .debug_selector(|| "view-switcher".into())
            .flex()
            .flex_col()
            .min_h_0()
            .w(WIDTH)
            .max_w_full()
            .overflow_hidden()
            .rounded(density.radius_lg)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface_panel)
            .shadow(Shadow::Large.layers(cx))
            .font_family(theme.fonts.ui.clone())
            .child(list)
            .child(foot);
        // Keeps it off the edges of a small window.
        let panel = div()
            .flex()
            .flex_col()
            .max_w_full()
            .max_h_full()
            .p_4()
            .child(panel);
        let scope = self.worktree.scope();
        let modal = popover::modal::<ViewSwitcher, _>(panel, opened, scope, window, cx);
        let switcher = div()
            .key_context(CONTEXT)
            .on_modifiers_changed(cx.listener(Self::follow_ctrl))
            .on_action(
                cx.listener(|this, _: &ShowView, window, cx| this.show_selected_view(window, cx)),
            )
            .on_action(cx.listener(|this, _: &StayHere, window, cx| {
                PopoverHost::<ViewSwitcher>::close_popover(this, window, cx)
            }))
            .child(modal);
        Some(switcher.into_any_element())
    }

    /// Returns the row's label too.
    fn view_row(&self, index: usize, view: &RecentView, cx: &App) -> (ListRow, SharedString) {
        let icon = |icon| Icon::new(icon).into_any_element();
        let main_view = self.main_view.read(cx);
        let (leading, label, detail): (AnyElement, SharedString, Option<SharedString>) = match view
        {
            RecentView::File(FileKey { path, .. }) => {
                let name = path.file_name().unwrap_or(path.as_os_str());
                let folder = path.parent().filter(|it| !it.as_os_str().is_empty());
                (
                    file_icon(path, &self.worktree.projects, cx).into_any_element(),
                    name.to_string_lossy().into_owned().into(),
                    folder.map(|it: &Path| it.display().to_string().into()),
                )
            }
            RecentView::Page(Source::Commit(sha)) => {
                let changes = self.worktree.changes(cx);
                let listed = changes.commit(sha).map(|commit| &commit.title);
                let state = self.worktree.state.read(cx);
                let title = listed.or_else(|| state.commit_title(sha)).cloned();
                let title = title.unwrap_or_else(|| "Commit".into());
                (icon(IconName::GitCommitHorizontal), title, None)
            }
            RecentView::Page(_) => (icon(IconName::Rows3), "Uncommitted changes".into(), None),
            RecentView::RunLog(_, name) => (
                icon(IconName::ScrollText),
                name.clone(),
                Some("Run log".into()),
            ),
            RecentView::Tab(_) => match main_view.item_tab_of(view, cx) {
                Some(tab) => (icon(tab.icon(cx)), tab.label(cx), None),
                // It closed while the list was open.
                None => (icon(IconName::X), "Closed".into(), None),
            },
            RecentView::PullRequests => {
                let panel = Panel::PullRequests;
                (icon(panel.icon()), panel.name().into(), None)
            }
            RecentView::PullRequest(pull) => (
                pull_request_icon(pull, &cx.theme().colors).into_any_element(),
                pull.title.clone(),
                Some(format!("#{}", pull.number).into()),
            ),
            RecentView::Conflicts => (icon(IconName::GitMerge), "Conflicts".into(), None),
        };
        let source = match view {
            RecentView::File(key) => Some(&key.source),
            RecentView::Page(source) => Some(source),
            _ => None,
        };
        let sha = source.and_then(Source::commit).map(|sha| {
            div()
                .font_family(cx.theme().fonts.code.clone())
                .typeset(cx.density().small)
                .text_color(cx.theme().colors.text_muted)
                .child(short_sha(sha).to_owned())
                .into_any_element()
        });
        let unsaved = match main_view.tab_of(view, cx) {
            Some(Tab::File(file)) => file.unsaved(cx),
            _ => false,
        };
        let unsaved = unsaved.then(|| {
            div()
                .size(dp(6.))
                .rounded_full()
                .bg(cx.theme().colors.text_muted)
                .into_any_element()
        });
        let mut row = ListRow::new(("recent-view", index), label.clone()).leading(leading);
        if let Some(detail) = detail {
            row = row.detail(detail);
        }
        if let Some(trailing) = sha.or(unsaved) {
            row = row.trailing(trailing);
        }
        (row, label)
    }
}
