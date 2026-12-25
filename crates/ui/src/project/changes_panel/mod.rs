//! The Changes panel: the branch as a timeline, with Git's controls in its header and the commit
//! box pinned under it. The project view holds it, tells it which file shows, and follows what
//! happens in it through [`ChangesEvent`].

mod amend;
mod commit_box;
mod controls;
mod description;
mod discarded;
mod files;
mod header;
mod menu;
mod merge_card;
pub(crate) mod merge_commits;
#[cfg(feature = "mocks")]
mod mocks;
mod stash;
mod timeline;
mod undo_line;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};

use components::PanelMessage;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription, Task,
    Window, div, prelude::*,
};
use model::{Claim, FileKey, InProgress, Load};
use theme::ActiveTheme;

pub(crate) use self::{
    amend::Rewrite, discarded::DiscardVerb, files::PART_OF_MERGE, stash::StashVerb,
};
use self::{menu::ChangesMenu, timeline::Timeline};
use super::{Control, FileLayout, TrustWanted, shown_worktree::ShownWorktree};
use crate::{
    control_notice::ControlNotice, editor::Mode, popover::Popover, text_input::TextInput,
    view_callback,
};

#[cfg(feature = "mocks")]
pub(super) use mocks::mocks;

/// What happened in the panel that the view it's in follows.
pub(crate) enum ChangesEvent {
    /// A file was picked to show: a row clicked, at the symbol clicked under it, or the first file
    /// an undone discard brought back.
    Picked { key: FileKey, symbol: Option<usize> },
    /// The way to settle the merge's conflicts was picked, at this file or the first one left.
    ResolvePicked(Option<PathBuf>),
    /// This uncommitted file was asked to be staged while it still has conflict markers, so it's
    /// left to resolve instead.
    MarkersLeft(PathBuf),
    /// The commit with this sha was opened, so its files show under it.
    CommitOpened(SharedString),
    /// The files were laid out another way, so no symbol is picked.
    LayoutChanged,
    /// Discard was picked for these uncommitted files.
    DiscardPicked(Vec<PathBuf>),
    /// Discard all was picked.
    DiscardAllPicked,
    /// Git took uncommitted files away: a commit, an amend, a stash, or a rebase going on or
    /// aborted.
    UncommittedTaken,
    /// A stash came back.
    StashRestored,
    /// The commit with this sha came off the branch, and its files are uncommitted again.
    CommitUndone(SharedString),
    /// Something asked of the panel, maybe while another one shows, answers in it: with a hint, a
    /// warning, or the files of a commit being undone.
    Answered,
}

/// The Changes panel of the worktree a project view shows.
pub(crate) struct ChangesPanel {
    worktree: ShownWorktree,
    /// The notices on the view's controls and on these, one tooltip at a time between them.
    notice: Entity<ControlNotice<Control>>,
    /// The view's focus, which the menu and the warning hand back when what had it before is gone.
    focus_handle: FocusHandle,

    /// The file the main view shows, which the view tells it whenever it changes.
    selected: Option<FileKey>,
    /// The symbol picked in the file the view shows.
    selected_symbol: Option<usize>,

    layout: FileLayout,
    uncommitted_open: bool,
    /// Whether every earlier commit read shows, rather than the first few.
    earlier_expanded: bool,
    open_commit: Option<SharedString>,
    hovered_commit: Option<SharedString>,
    /// Files whose symbols are hidden in the symbol layout.
    folded: Vec<FileKey>,
    /// How the editor shows files while this panel shows: their changes, until another mode is
    /// picked here.
    editor_mode: Mode,
    timeline: Timeline,
    /// The menu on an uncommitted file's row, or the More button's.
    menu: Popover<ChangesMenu>,
    /// The file row under the pointer.
    hovered: Option<FileKey>,
    /// The file row whose path shows, once the pointer rested on it.
    tooltip: Option<FileKey>,
    tooltip_delay: Option<Task<()>>,
    /// Set after Ctrl Shift C, until the tooltip goes back to the path.
    copied: Option<Task<()>>,

    message: Entity<TextInput>,
    /// What was typed there when a merge stopped, which is for another commit.
    typed_before_merge: SharedString,
    /// The commit the commit box is amending, which only counts while it's the newest.
    amending: Option<SharedString>,
    /// The warning about changing a pushed commit, while it waits for an answer.
    warning: Popover<Rewrite>,

    /// Whether Abort was pressed once, so it asks before it aborts.
    abort_armed: bool,
    /// Whether the Pull button's menu is open, and the action filled in it for a mock.
    pull_menu: bool,
    pull_menu_highlighted: Option<usize>,
    /// Claims on the results of the Git work behind each control the last frame drew, while the
    /// window is active, so a failure one of them shows doesn't also toast.
    claims: RefCell<Vec<Claim>>,
    /// Whether the frame being drawn claims, as it does while the window is active.
    claiming: Cell<bool>,
    _subscriptions: [Subscription; 4],
}

impl EventEmitter<ChangesEvent> for ChangesPanel {}

impl EventEmitter<TrustWanted> for ChangesPanel {}

impl Focusable for ChangesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ChangesPanel {
    /// The panel on `worktree`, which wants the earlier commits it shows read from now on.
    pub(super) fn new(
        worktree: ShownWorktree,
        notice: Entity<ControlNotice<Control>>,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let message = cx.new(|cx| {
            let mut input = TextInput::area(commit_box::ROWS, cx);
            input.set_placeholder("Commit message", cx);
            input
        });
        let earlier = timeline::earlier_to_read(false);
        let ShownWorktree {
            projects, state, ..
        } = &worktree;
        projects.update(cx, |projects, cx| {
            projects.set_earlier(worktree.path.clone(), earlier, cx)
        });
        let _subscriptions = [
            cx.observe(state, |_, _, cx| cx.notify()),
            cx.observe(projects, |_, _, cx| cx.notify()),
            cx.observe(&notice, |_, _, cx| cx.notify()),
            cx.subscribe(projects, Self::finished),
        ];
        Self {
            worktree,
            notice,
            focus_handle,
            selected: None,
            selected_symbol: None,
            layout: FileLayout::List,
            uncommitted_open: true,
            earlier_expanded: false,
            open_commit: None,
            hovered_commit: None,
            folded: Vec::new(),
            editor_mode: Mode::Changes,
            timeline: Timeline::new(),
            menu: Popover::default(),
            hovered: None,
            tooltip: None,
            tooltip_delay: None,
            copied: None,
            message,
            amending: None,
            warning: Popover::default(),
            typed_before_merge: SharedString::default(),
            abort_armed: false,
            pull_menu: false,
            pull_menu_highlighted: None,
            claims: RefCell::default(),
            claiming: Cell::new(false),
            _subscriptions,
        }
    }

    /// Shows the rows of the file the view shows, and of the symbol picked in it, as selected.
    pub(super) fn set_selected(
        &mut self,
        selected: Option<FileKey>,
        symbol: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.selected = selected;
        self.selected_symbol = symbol;
        cx.notify();
    }

    pub(super) fn editor_mode(&self) -> Mode {
        self.editor_mode
    }

    pub(super) fn set_editor_mode(&mut self, mode: Mode) {
        self.editor_mode = mode;
    }

    /// Reads the worktree's changes again, as Try again does after a read failed.
    pub(super) fn read_changes(&mut self, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        self.worktree
            .projects
            .update(cx, |projects, cx| projects.read_changes(worktree, cx))
            .detach();
    }

    /// What shows in place of the timeline until the changes are read: a spinner, or why the
    /// read failed. The view starts a read when there's none, so no read yet is one to come.
    fn changes_message(&self, cx: &mut Context<Self>) -> Option<PanelMessage> {
        match self.worktree.state.read(cx).changes_load() {
            Some(Load::Ready(_)) => None,
            Some(Load::Failed(why)) => Some(
                PanelMessage::failed("changes-message", "Couldn't read changes", why.clone())
                    .on_retry(view_callback(cx, |this: &mut Self, _, cx| {
                        this.read_changes(cx)
                    })),
            ),
            Some(Load::Loading) | None => {
                Some(PanelMessage::loading("changes-message", "Reading changes"))
            }
        }
    }
}

impl Render for ChangesPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The controls drawn claim again, as this frame draws them.
        self.claims.get_mut().clear();
        self.claiming.set(window.is_window_active());
        let changes = self.worktree.changes(cx);
        self.update_timeline(&changes, window, cx);
        let colors = &cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .border_r_1()
            .border_color(colors.border_subtle)
            .bg(colors.surface_panel)
            .child(self.header(&changes, cx))
            .children(changes.in_progress.as_ref().map(|unfinished| {
                match unfinished {
                    InProgress::Merge(merging) if !merging.conflicted.is_empty() => {
                        self.merge_card(merging, &changes, cx).into_any_element()
                    }
                    _ => header::unfinished_strip(unfinished, changes.conflicted_count(), cx)
                        .into_any_element(),
                }
            }))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .pl_1()
                    .pr_2()
                    .map(|body| match self.changes_message(cx) {
                        Some(message) => body.child(message),
                        None => body.child(self.timeline(cx)),
                    }),
            )
            .child(self.commit_box(&changes, cx))
            .children(self.changes_menu(cx))
            .children(self.rewrite_warning(window, cx))
    }
}
