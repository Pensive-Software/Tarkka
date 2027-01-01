//! The screen that settles the conflicts of what's in progress, in place of the whole window. The
//! project view keeps it until that ends, so what was answered is there to come back to.

mod binary_file;
mod binary_panes;
mod commits_list;
mod file;
mod files_list;
mod finishing;
#[cfg(feature = "mocks")]
mod mocks;
mod round;
mod settling;
mod shown_file;
mod starting_over;
mod step_bar;
mod stops;
mod text_file;
mod title;

use std::path::Path;

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle, Subscription, Window,
    actions, div, prelude::*,
};
use model::InProgress;
use theme::{ActiveTheme, Dp, dp};

#[cfg(feature = "mocks")]
pub(super) use self::mocks::mocks;
use self::{
    file::ConflictFile,
    round::{Round, drop_pictures},
    stops::{Stop, Stops},
};
use super::{CommitStaged, Control, TrustWanted, shown_worktree::ShownWorktree};
use crate::{
    editor::{ConflictStep, Editor},
    key_binding,
    slow_load::fade_in,
    while_drawn::keep_while_drawn,
};

actions!(conflict_screen, [StepForward, StepBack, TakeBack, Leave]);

const CONTEXT: &str = "ConflictScreen";
/// Set beside [`CONTEXT`] while the result has the keyboard, where a space is only a space.
const TYPING: &str = "typing";
/// Over the step bar and under it.
const BAR_ROOM: Dp = dp(24.);

pub(super) fn bind_keys(cx: &mut App) {
    let stepping = format!("{CONTEXT} && !{TYPING}");
    cx.bind_keys([
        key_binding("space", StepForward, Some(&stepping), cx),
        key_binding("shift-space", StepBack, Some(&stepping), cx),
        key_binding("secondary-z", TakeBack, Some(&stepping), cx),
        key_binding("escape", Leave, Some(CONTEXT), cx),
        key_binding("secondary-enter", CommitStaged, Some(CONTEXT), cx),
    ]);
}

pub(super) enum ScreenEvent {
    /// The user went back to the project, with everything as they left it.
    Left,
    /// Sent once every file is settled and saved. In a rebase this goes on to the next commit, and
    /// a stash's conflicts just end, with the stash dropped.
    CommitWanted,
    /// As [`Self::CommitWanted`], but the stash stays.
    KeepStashWanted,
    AbortWanted,
}

pub(crate) struct ConflictScreen {
    worktree: ShownWorktree,
    round: Round,
    /// Whether this rebase went on from a commit settled here, which only aborting undoes.
    finished_a_round: bool,
    commits_scroll: ScrollHandle,
    focus_handle: FocusHandle,
    _projects_changed: Subscription,
}

impl EventEmitter<ScreenEvent> for ConflictScreen {}

impl EventEmitter<TrustWanted> for ConflictScreen {}

impl Focusable for ConflictScreen {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ConflictScreen {
    pub fn new(worktree: ShownWorktree, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let projects_changed = cx.observe_in(&worktree.projects, window, |this, _, window, cx| {
            this.stop_typing(window, cx);
            cx.notify()
        });
        let mut screen = Self {
            worktree,
            round: Round::new(None),
            finished_a_round: false,
            commits_scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            _projects_changed: projects_changed,
        };
        screen.list_files(window, cx);
        cx.on_release(|screen, cx| drop_pictures(&screen.round.files, cx))
            .detach();
        screen
    }

    /// Without a path, shows the first file that's left.
    pub fn open(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        let file = match path {
            Some(path) => self.round.position(path),
            None => (self.round.files.iter()).position(|file| !file.is_settled(&self.worktree, cx)),
        };
        let last = self.round.files.len().saturating_sub(1);
        self.show_file(file.unwrap_or(last), cx);
        self.round.turned = None;
    }

    /// Shows the round Git is in now. The project calls it once what Git did has been read.
    pub fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list_files(window, cx);
        for file in &mut self.round.files {
            file.follow(&self.worktree, cx);
        }
        self.follow_binaries(cx);
        cx.notify();
    }

    /// Keeps what's open of the files it has already, unless it's another round.
    fn list_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        let in_progress = changes.in_progress.as_ref();
        let stopped = changes.stopped();
        if self.round.stopped != stopped {
            let both = self.round.stopped.as_ref().zip(stopped.as_ref());
            self.finished_a_round = both.is_some_and(|(had, now)| now.goes_on_from(had));
            drop_pictures(&self.round.files, cx);
            self.round = Round::new(stopped);
            if let Some(rebasing) = changes.rebasing() {
                (self.commits_scroll).scroll_to_item(rebasing.step.saturating_sub(1));
            }
        }
        let paths = in_progress.map_or(&[][..], InProgress::conflicted);
        if self.round.files.iter().map(|file| &file.path).eq(paths) {
            return;
        }
        let shown = self.shown_path().map(Path::to_path_buf);
        let mut had = std::mem::take(&mut self.round.files);
        for path in paths {
            let kept = had.iter().position(|file| file.path == *path);
            let file = match kept {
                Some(at) => had.remove(at),
                None => ConflictFile::new(path.clone()),
            };
            self.round.files.push(file);
        }
        drop_pictures(&had, cx);
        let shown = shown.and_then(|path| self.round.position(&path));
        self.round.shown = shown.unwrap_or(0);
        self.read_files(window, cx);
    }

    /// Reads the files that haven't been, one at a time, so having many doesn't start a Git
    /// for each at once.
    fn read_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.round.reading = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(Some((path, read))) = this.update(cx, |this, cx| {
                let file = this.round.next_unread()?;
                Some((file.path.clone(), file.read(&this.worktree, cx)))
            }) {
                let read = read.await;
                let arrived = this.update_in(cx, |this, window, cx| {
                    if let Some(file) = this.round.file_mut(&path) {
                        file.show(read, &this.worktree, window, cx);
                        this.arrive(cx);
                    }
                    cx.notify();
                });
                if arrived.is_err() {
                    return;
                }
            }
        }));
    }

    fn arrive(&mut self, cx: &mut Context<Self>) {
        let read = self.round.shown_file().is_some_and(ConflictFile::is_read);
        if self.round.arriving && read {
            self.round.arriving = false;
            let stop = self.stops(cx).first_in(self.round.shown);
            self.mark(stop, cx);
            // One that couldn't be saved or staged when it was answered gets another try.
            self.follow_answers(&self.round.files[self.round.shown].path.clone(), cx);
        }
    }

    fn mark(&mut self, stop: Stop, cx: &mut Context<Self>) {
        if let Some(text) = self.round.files[stop.file].text() {
            (text.editor).update(cx, |editor, cx| editor.show_conflict(stop.conflict, cx));
        }
    }

    fn show_file(&mut self, file: usize, cx: &mut Context<Self>) {
        self.round.turn_to(file);
        self.round.arriving = true;
        self.arrive(cx);
        cx.notify();
    }

    fn stops(&self, cx: &App) -> Stops {
        let files = self.round.files.iter();
        Stops::new(files.map(|file| file.answered(file.is_settled(&self.worktree, cx), cx)))
    }

    fn at(&self, cx: &App) -> Stop {
        let editor = self.editor().map(|editor| editor.read(cx));
        Stop {
            file: self.round.shown,
            conflict: editor.and_then(|it| it.current_conflict()).unwrap_or(0),
        }
    }

    /// With none left to answer, a step forward goes nowhere, so Space held down never commits.
    fn step(&mut self, step: ConflictStep, cx: &mut Context<Self>) {
        let (stops, at) = (self.stops(cx), self.at(cx));
        let to = match step {
            ConflictStep::Next => stops.after(at),
            ConflictStep::Previous => stops.before(at),
        };
        if let Some(to) = to.filter(|to| *to != at) {
            self.go_to(to, cx);
        }
    }

    fn go_to(&mut self, stop: Stop, cx: &mut Context<Self>) {
        self.round.turn_to(stop.file);
        self.round.arriving = !self.round.files[stop.file].is_read();
        self.mark(stop, cx);
        cx.notify();
    }

    fn step_forward(&mut self, _: &StepForward, _: &mut Window, cx: &mut Context<Self>) {
        self.step(ConflictStep::Next, cx);
    }

    fn step_back(&mut self, _: &StepBack, _: &mut Window, cx: &mut Context<Self>) {
        self.step(ConflictStep::Previous, cx);
    }

    fn leave(&mut self, _: &Leave, window: &mut Window, cx: &mut Context<Self>) {
        if self.disarm_abort(cx) || self.disarm_resolve(cx) {
            return;
        }
        match self.is_typing(window, cx) {
            true => window.focus(&self.focus_handle, cx),
            false => cx.emit(ScreenEvent::Left),
        }
    }

    /// Whether the result, or the field that searches it, has the keyboard.
    fn is_typing(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle.contains_focused(window, cx) && !self.focus_handle.is_focused(window)
    }

    /// `line` counts from zero.
    pub fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor().filter(|_| !self.is_ending(cx));
        if let Some(editor) = editor.cloned() {
            editor.update(cx, |editor, cx| editor.go_to_line(line, window, cx));
            window.focus(&editor.focus_handle(cx), cx);
        }
    }

    /// `None` for a file with no lines, or until it's read.
    pub fn editor(&self) -> Option<&Entity<Editor>> {
        Some(&self.round.shown_file()?.text()?.editor)
    }

    pub fn shown_path(&self) -> Option<&Path> {
        self.round.shown_file().map(|file| file.path.as_path())
    }
}

impl Render for ConflictScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.is_window_active() {
            let projects = self.worktree.projects.read(cx);
            let shows = [Control::Commit, Control::Abort].map(Control::shows);
            let claims: Vec<_> = (shows.into_iter().flatten())
                .map(|work| projects.claim_running(&self.worktree.path, work))
                .collect();
            keep_while_drawn("claims", window, |_| claims);
        }
        let context = match self.is_typing(window, cx) {
            true => format!("{CONTEXT} {TYPING}"),
            false => CONTEXT.to_owned(),
        };
        let screen = div()
            .id("conflict-screen")
            .key_context(context.as_str())
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::step_forward))
            .on_action(cx.listener(Self::step_back))
            .on_action(cx.listener(Self::take_back))
            .on_action(cx.listener(Self::leave))
            .on_action(cx.listener(Self::commit_staged))
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .bg(cx.theme().colors.surface_app)
            .child(self.files_list(cx))
            .child(self.shown_file(window, cx))
            // Over everything here that a click would change.
            .children(self.is_ending(cx).then(|| {
                let cover = div().absolute().inset_0();
                cover.block_mouse_except_scroll()
            }));
        fade_in(screen, "conflict-screen-opens")
    }
}
