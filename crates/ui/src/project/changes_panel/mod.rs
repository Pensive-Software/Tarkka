//! The Changes panel: the branch as a timeline, with Git's controls in its header and the commit
//! box pinned under it. The view around it follows what happens here through [`ChangesEvent`].

mod amend;
mod commit_box;
mod controls;
mod discarded;
mod files;
mod header;
mod history;
mod hovered;
mod in_progress;
mod in_progress_card;
mod menu;
pub(crate) mod merge_commits;
#[cfg(feature = "mocks")]
mod mocks;
mod revert;
mod search;
mod stash;
mod timeline;
mod undo_line;
mod unsaved;

use std::{collections::HashMap, path::PathBuf};

use components::{PanelMessage, after_layout};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription, Task,
    Window, div, prelude::*,
};
use model::{Claim, FileKey, Load, Source, Stopped};
use settings::Settings;
use theme::ActiveTheme;

pub(super) use self::files::status_color;
pub(crate) use self::{amend::Rewrite, discarded::DiscardVerb, files::part_of, stash::StashVerb};
use self::{
    files::index_in, header::PullMenu, history::EveryCommit, hovered::HoveredRow,
    menu::ChangesMenu, search::Search, stash::LastStash, timeline::Timeline, unsaved::Taking,
};
use super::{
    Control, TrustWanted,
    selected_file::{SelectedFile, SelectionMoved},
    shown_worktree::ShownWorktree,
};
use crate::{
    changed_files::{FileLayout, Toggled, outline},
    control_notice::ControlNotice,
    popover::Popover,
    read_error,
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
    /// The commit with this sha was picked, and its files show under it once they're read.
    CommitOpened(SharedString),
    /// Discard was picked for these uncommitted files.
    DiscardPicked(Vec<PathBuf>),
    DeletePicked(PathBuf),
    /// Discard all was picked.
    DiscardAllPicked,
    /// Git took uncommitted files away: a commit, an amend, a stash, or a rebase going on or
    /// aborted.
    UncommittedTaken,
    /// A stash came back.
    StashRestored,
    /// The commit with this sha came off the branch, and its files are uncommitted again.
    CommitUndone(SharedString),
    /// A commit's opposite was staged, maybe with conflicts to settle.
    Reverted,
    /// Something asked of the panel, maybe while another one shows, answers in it: with a hint, a
    /// warning, or the files of a commit being undone.
    Answered,
}

pub(crate) struct ChangesPanel {
    worktree: ShownWorktree,
    /// The notices on the view's controls and on these, one tooltip at a time between them.
    notice: Entity<ControlNotice<Control>>,
    /// The view's focus, which the menu and the dialogs hand back when what had it before is gone.
    focus_handle: FocusHandle,

    selected_file: Entity<SelectedFile>,
    /// The folders opened or closed by hand in each list.
    toggled: HashMap<Source, Toggled>,

    uncommitted_open: bool,
    /// Shows every commit once they're read, rather than the first few of the base's.
    expanded: bool,
    search: Option<Search>,
    every_commit: Option<EveryCommit>,
    open_commit: Option<SharedString>,
    /// Waits for the files of the commit to open next, for its rows to come all at once.
    opening: Option<Task<()>>,
    timeline: Timeline,
    last_stash: Option<LastStash>,
    menu: Popover<ChangesMenu>,
    hovered: HoveredRow,

    message: Entity<TextInput>,
    /// What was typed there when a merge stopped, which is for another commit.
    typed_before_merge: SharedString,
    /// What Git offered to commit that merge with.
    merge_message: Option<SharedString>,
    /// The commit the commit box is amending, which only counts while it's the newest.
    amending: Option<SharedString>,
    /// The commit whose menu opened last, whose row shows how reverting it goes.
    reverting: Option<SharedString>,
    warning: Popover<Rewrite>,
    /// What waits for an answer about edits that aren't saved.
    unsaved: Popover<Taking>,

    pull_menu: Popover<PullMenu>,
    /// What Abort asks about before it aborts it.
    aborting: Option<Stopped>,
    _open: Claim,
    _subscriptions: [Subscription; 6],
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
        selected_file: Entity<SelectedFile>,
        notice: Entity<ControlNotice<Control>>,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let message = cx.new(|cx| {
            let mut input = TextInput::area(commit_box::ROWS, cx);
            input.set_placeholder("Commit message", cx);
            input
        });
        let ShownWorktree {
            projects, state, ..
        } = &worktree;
        projects.update(cx, |projects, cx| {
            projects.set_earlier(worktree.path.clone(), timeline::EARLIER_READ, cx)
        });
        let _subscriptions = [
            cx.observe(state, |this, _, cx| this.follow_changes(cx)),
            cx.observe(projects, |_, _, cx| cx.notify()),
            cx.subscribe(&selected_file, Self::follow_selection),
            cx.observe(&notice, |_, _, cx| cx.notify()),
            cx.subscribe(projects, Self::finished),
            cx.observe_global::<Settings>(|this, cx| {
                this.find_commits(cx);
                cx.notify()
            }),
        ];
        let _open = projects.read(cx).claim_open(&worktree.path);
        Self {
            worktree,
            notice,
            focus_handle,
            selected_file,
            toggled: HashMap::new(),
            uncommitted_open: true,
            expanded: false,
            search: None,
            every_commit: None,
            open_commit: None,
            opening: None,
            timeline: Timeline::new(),
            last_stash: None,
            menu: Popover::default(),
            hovered: HoveredRow::default(),
            message,
            amending: None,
            reverting: None,
            warning: Popover::default(),
            unsaved: Popover::default(),
            typed_before_merge: SharedString::default(),
            merge_message: None,
            pull_menu: Popover::default(),
            aborting: None,
            _open,
            _subscriptions,
        }
    }

    /// Once Git has gone on from where Abort asked, aborting would lose something else.
    fn follow_changes(&mut self, cx: &mut Context<Self>) {
        if self.aborting != self.worktree.changes(cx).stopped() {
            self.aborting = None;
        }
        self.follow_head(cx);
        cx.notify();
    }

    /// Lets the folders that the selection moved into or out of open and close by themselves again,
    /// and brings its row into view.
    fn follow_selection(
        &mut self,
        selected: Entity<SelectedFile>,
        SelectionMoved { from }: &SelectionMoved,
        cx: &mut Context<Self>,
    ) {
        let to = selected.read(cx).key();
        let state = self.worktree.state.read(cx);
        for (source, toggled) in &mut self.toggled {
            let files = state.changed_files(source);
            let paths = files.iter().map(|file| file.path.as_path());
            let entries = outline::entries(FileLayout::Tree, paths);
            let [from, to] = [from.as_ref(), to].map(|key| index_in(source, files, key));
            outline::moved(&entries, from, to, toggled);
        }
        self.timeline.follow = true;
        cx.notify();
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
            Some(Load::Failed(why)) => {
                let title = "Couldn't read changes";
                let problem = read_error::problem("changes-problem", title, why, cx)
                    .in_panel()
                    .on_retry(view_callback(cx, |this: &mut Self, _, cx| {
                        this.read_changes(cx)
                    }));
                Some(PanelMessage::problem("changes-message", problem))
            }
            Some(Load::Loading) | None => {
                Some(PanelMessage::loading("changes-message", "Reading changes"))
            }
        }
    }
}

impl Render for ChangesPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.hovered.keep_while_drawn(window);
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
            .children(
                (changes.in_progress.as_ref())
                    .map(|in_progress| self.in_progress_card(in_progress, &changes, cx)),
            )
            .children(self.search_box(window, cx))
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
            .children(self.unsaved_dialog(window, cx))
    }
}
