//! The Changes panel: the branch as a timeline, with Git's controls in its header and the commit
//! box pinned under it. The view around it follows what happens here through [`ChangesEvent`].

mod amend;
mod commit_box;
mod conflict_card;
mod controls;
mod description;
mod discarded;
mod files;
mod header;
mod in_progress;
mod menu;
pub(crate) mod merge_commits;
#[cfg(feature = "mocks")]
mod mocks;
mod stash;
mod timeline;
mod undo_line;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
};

use components::{PanelMessage, after_layout};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription, Task,
    Window, div, prelude::*,
};
use model::{Claim, FileKey, Load, Source};
use settings::Settings;
use theme::ActiveTheme;

pub(super) use self::files::status_color;
pub(crate) use self::{amend::Rewrite, discarded::DiscardVerb, files::part_of, stash::StashVerb};
use self::{files::index_in, menu::ChangesMenu, timeline::Timeline};
use super::{Control, TrustWanted, shown_worktree::ShownWorktree};
use crate::{
    changed_files::{FileLayout, Toggled, outline},
    control_notice::ControlNotice,
    editor::Mode,
    popover::Popover,
    text_input::TextInput,
    view_callback,
};

#[cfg(feature = "mocks")]
pub(super) use mocks::mocks;

pub(crate) enum ChangesEvent {
    /// A row was clicked, or an undone discard brought this file back first.
    Picked(FileKey),
    /// Resolving was asked for, at this file or at the first one left.
    ResolvePicked(Option<PathBuf>),
    /// This file was asked to be staged while it still has conflict markers.
    MarkersLeft(PathBuf),
    /// The commit with this sha was opened, so its files show under it.
    CommitOpened(SharedString),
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

pub(crate) struct ChangesPanel {
    worktree: ShownWorktree,
    /// The notices on the view's controls and on these, one tooltip at a time between them.
    notice: Entity<ControlNotice<Control>>,
    /// The view's focus, which the menu and the warning hand back when what had it before is gone.
    focus_handle: FocusHandle,

    /// The file the main view shows, which the view tells it whenever it changes.
    selected: Option<FileKey>,
    /// The folders opened or closed by hand in each list.
    toggled: HashMap<Source, Toggled>,

    uncommitted_open: bool,
    /// Shows every earlier commit read, rather than the first few.
    earlier_expanded: bool,
    open_commit: Option<SharedString>,
    hovered_commit: Option<SharedString>,
    /// How the editor shows files while this panel shows: their changes, until another mode is
    /// picked here.
    editor_mode: Mode,
    timeline: Timeline,
    menu: Popover<ChangesMenu>,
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
    warning: Popover<Rewrite>,

    abort_armed: bool,
    /// The highlighted action is for mocks.
    pull_menu: bool,
    pull_menu_highlighted: Option<usize>,
    /// Claims on the results of the Git work behind each control the last frame drew, while the
    /// window is active, so a failure one of them shows doesn't also toast.
    claims: RefCell<Vec<Claim>>,
    /// Whether the frame being drawn claims, as it does while the window is active.
    claiming: Cell<bool>,
    _subscriptions: [Subscription; 5],
}

impl EventEmitter<ChangesEvent> for ChangesPanel {}

impl EventEmitter<TrustWanted> for ChangesPanel {}

impl Focusable for ChangesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ChangesPanel {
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
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
        ];
        Self {
            worktree,
            notice,
            focus_handle,
            selected: None,
            toggled: HashMap::new(),
            uncommitted_open: true,
            earlier_expanded: false,
            open_commit: None,
            hovered_commit: None,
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

    pub(super) fn set_selected(&mut self, selected: Option<FileKey>, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        for (source, toggled) in &mut self.toggled {
            let files = changes.files(source);
            let paths = files.iter().map(|file| file.path.as_path());
            let entries = outline::entries(FileLayout::Tree, paths);
            let [from, to] =
                [&self.selected, &selected].map(|key| index_in(source, files, key.as_ref()));
            outline::moved(&entries, from, to, toggled);
        }
        self.selected = selected;
        self.timeline.follow = true;
        cx.notify();
    }

    pub(super) fn editor_mode(&self) -> Mode {
        self.editor_mode
    }

    pub(super) fn set_editor_mode(&mut self, mode: Mode) {
        self.editor_mode = mode;
    }

    pub(super) fn read_changes(&mut self, cx: &mut Context<Self>) {
        let worktree = self.worktree.path.clone();
        self.worktree
            .projects
            .update(cx, |projects, cx| projects.read_changes(worktree, cx))
            .detach();
    }

    /// The view starts a read when there's none, so no read yet is one to come.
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
        if std::mem::take(&mut self.timeline.follow) {
            // Once the rows that are new have been measured.
            let this = cx.weak_entity();
            after_layout(window, move |window, cx| {
                this.update(cx, |this, cx| this.follow_reading(window, cx))
                    .ok();
            });
        }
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
                match unfinished.conflicted().is_empty() {
                    true => header::unfinished_strip(unfinished, cx).into_any_element(),
                    false => self
                        .conflict_card(unfinished, &changes, cx)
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
