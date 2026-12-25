//! The screen that settles the conflicts of a merge or a rebase, in place of the whole window: the
//! files it stopped on, the one being settled with ours, the result and theirs side by side, and the
//! steps through every conflict. It never moves on by itself. The project view opens it and takes it
//! away, and keeps it until the merge or the rebase ends, so what was answered is there to come back
//! to.

mod binary_file;
mod binary_panes;
mod commits_list;
mod file;
mod files_list;
mod finishing;
#[cfg(feature = "mocks")]
mod mocks;
mod picture;
mod settling;
mod shown_file;
mod starting_over;
mod step_bar;
mod stops;
mod title;

use std::{cmp::Ordering, path::Path};

use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle, Subscription, Task,
    Window, actions, div, prelude::*,
};
use model::{Finished, GitWork, InProgress, Rebasing, Replayed};
use theme::{ActiveTheme, Dp, dp};

#[cfg(feature = "mocks")]
pub(super) use self::mocks::mocks;
use self::{
    file::ConflictFile,
    finishing::Ending,
    settling::Given,
    stops::{Stop, Stops},
};
use super::{CommitStaged, TrustWanted, shown_worktree::ShownWorktree};
use crate::{
    editor::{ConflictStep, ConflictsPassed, Editor},
    key_binding,
    slow_load::fade_in,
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

/// What the user asked for that the project does.
pub(super) enum ScreenEvent {
    /// To go back to the project, with everything as they left it.
    Left,
    /// To commit the merge, or the commit the rebase stopped on and go on to the next, with every
    /// file settled and saved.
    CommitWanted,
    /// To abort the merge or the rebase.
    AbortWanted,
}

pub(crate) struct ConflictScreen {
    worktree: ShownWorktree,
    /// The commit the rebase stopped on, whose files these are. None in a merge.
    commit: Option<Replayed>,
    /// Whether this rebase went on from a commit settled here, which only aborting undoes.
    went_on: bool,
    commits_scroll: ScrollHandle,
    /// Every file it stopped on, settled or not, in Git's order.
    files: Vec<ConflictFile>,
    /// Which file shows.
    shown: usize,
    /// Which way the last step to another file went, and how many there have been.
    turned: Option<(ConflictStep, usize)>,
    /// Whether the shown file goes to the first conflict it has left once it's read.
    arriving: bool,
    /// Reads the files one after another, the shown one first.
    reading: Option<Task<()>>,
    /// What Cmd Z takes back, the latest last.
    given: Vec<Given>,
    ending: Ending,
    focus_handle: FocusHandle,
    _editors: Vec<Subscription>,
    _followed: [Subscription; 3],
}

impl EventEmitter<ScreenEvent> for ConflictScreen {}

impl EventEmitter<TrustWanted> for ConflictScreen {}

impl Focusable for ConflictScreen {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ConflictScreen {
    /// The screen of what's left to finish in `worktree`, on the first file it has left.
    pub fn new(worktree: ShownWorktree, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let followed = [
            cx.observe_in(&worktree.state, window, |this, _, window, cx| {
                this.follow_worktree(window, cx)
            }),
            cx.observe_in(&worktree.projects, window, |this, _, window, cx| {
                this.stop_typing(window, cx);
                cx.notify()
            }),
            cx.subscribe_in(
                &worktree.projects,
                window,
                |this, _, finished: &Finished, window, cx| {
                    if this.worktree.went_on(finished) {
                        this.follow_worktree(window, cx)
                    }
                },
            ),
        ];
        let mut screen = Self {
            worktree,
            commit: None,
            went_on: false,
            commits_scroll: ScrollHandle::new(),
            files: Vec::new(),
            shown: 0,
            turned: None,
            arriving: true,
            reading: None,
            given: Vec::new(),
            ending: Ending::default(),
            focus_handle: cx.focus_handle(),
            _editors: Vec::new(),
            _followed: followed,
        };
        screen.list_files(window, cx);
        cx.on_release(Self::drop_pictures).detach();
        screen
    }

    /// Shows the file at `path`, or without one the first that's left, at the first conflict
    /// that waits there.
    pub fn open(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        let file = match path {
            Some(path) => self.files.iter().position(|file| file.path == path),
            None => (self.files.iter()).position(|file| !file.is_settled(&self.worktree, cx)),
        };
        let last = self.files.len().saturating_sub(1);
        self.show_file(file.unwrap_or(last), cx);
        self.turned = None;
    }

    /// Takes the files it stopped on, keeping what's open of those it has already. The next commit
    /// a rebase stops on starts afresh, even with a file the last one had.
    fn list_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.worktree.changes(cx);
        let in_progress = changes.in_progress.as_ref();
        let paths = in_progress.map_or(&[][..], InProgress::conflicted).to_vec();
        self.follow_commit(changes.rebasing());
        if self.files.iter().map(|file| &file.path).eq(paths.iter()) {
            return;
        }
        let shown = self.files.get(self.shown).map(|file| file.path.clone());
        let mut had = std::mem::take(&mut self.files);
        for path in paths {
            let kept = had.iter().position(|file| file.path == path);
            let file = match kept {
                Some(at) => had.remove(at),
                None => ConflictFile::new(path, &self.worktree, window, cx),
            };
            self.files.push(file);
        }
        self._editors = (self.files.iter())
            .flat_map(|file| {
                [
                    cx.observe(&file.editor, |_, _, cx| cx.notify()),
                    cx.subscribe_in(&file.editor, window, Self::answered),
                    cx.subscribe(&file.editor, Self::conflicts_settled),
                    cx.subscribe(&file.editor, |this, _, ConflictsPassed(step), cx| {
                        this.step(*step, cx)
                    }),
                ]
            })
            .collect();
        let shown = shown.and_then(|path| self.files.iter().position(|file| file.path == path));
        self.shown = shown.unwrap_or(0);
        self.read_files(cx);
    }

    /// Forgets the last commit's files and answers once the rebase has stopped on another.
    fn follow_commit(&mut self, rebasing: Option<&Rebasing>) {
        let commit = rebasing.and_then(Rebasing::stopped);
        if self.commit.as_ref() == commit {
            return;
        }
        self.went_on = self.commit.is_some();
        self.commit = commit.cloned();
        if let Some(rebasing) = rebasing {
            (self.commits_scroll).scroll_to_item(rebasing.step.saturating_sub(1));
        }
        self.files.clear();
        self.given.clear();
        self.ending = Ending::default();
        self.turned = None;
        self.arriving = true;
    }

    /// Follows what Git says of the files, such as one settled outside Tarkka. While Git makes a
    /// rebase's commits, the files stay the ones settled here until it stops on another.
    fn follow_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.worktree.is_running(GitWork::ContinueRebase, cx) {
            return;
        }
        self.list_files(window, cx);
        for file in &self.files {
            let settled = file.is_settled(&self.worktree, cx);
            (file.editor).update(cx, |editor, cx| editor.set_conflicted(!settled, cx));
        }
        self.follow_binaries(cx);
        cx.notify();
    }

    /// Reads the files that haven't been, one at a time, so having many doesn't start a Git
    /// for each at once.
    fn read_files(&mut self, cx: &mut Context<Self>) {
        self.reading = Some(cx.spawn(async move |this, cx| {
            while let Ok(Some((path, read))) = this.update(cx, |this, cx| {
                let shown = first_unread(&this.files, this.shown)?;
                let file = &mut this.files[shown];
                Some((file.path.clone(), file.read(&this.worktree, cx)))
            }) {
                let read = read.await;
                let arrived = this.update(cx, |this, cx| {
                    if let Some(at) = this.files.iter().position(|file| file.path == path) {
                        this.files[at].show(read, &this.worktree, cx);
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

    /// Goes to the first conflict the shown file has left, once it's read.
    fn arrive(&mut self, cx: &mut Context<Self>) {
        if self.arriving && self.is_read() {
            self.arriving = false;
            let stop = self.stops(cx).first_in(self.shown);
            self.mark(stop, cx);
            // One that couldn't be saved or staged when it was answered gets another try.
            self.follow_answers(&self.files[self.shown].path.clone(), cx);
        }
    }

    /// Whether the shown file has been read.
    fn is_read(&self) -> bool {
        self.files
            .get(self.shown)
            .is_some_and(ConflictFile::is_read)
    }

    fn mark(&mut self, stop: Stop, cx: &mut Context<Self>) {
        (self.files[stop.file].editor)
            .update(cx, |editor, cx| editor.show_conflict(stop.conflict, cx));
    }

    /// Shows the `file`th file, at the first conflict it has left.
    fn show_file(&mut self, file: usize, cx: &mut Context<Self>) {
        self.turn_to(file);
        self.arriving = true;
        self.arrive(cx);
        cx.notify();
    }

    fn turn_to(&mut self, file: usize) {
        let turns = self.turned.map_or(0, |(_, turns)| turns);
        let way = match file.cmp(&self.shown) {
            Ordering::Equal => return,
            Ordering::Greater => ConflictStep::Next,
            Ordering::Less => ConflictStep::Previous,
        };
        self.turned = Some((way, turns + 1));
        self.shown = file;
    }

    /// Every conflict there is, with whether each has its answers.
    fn stops(&self, cx: &App) -> Stops {
        let files = self.files.iter();
        Stops::new(files.map(|file| file.answered(file.is_settled(&self.worktree, cx), cx)))
    }

    /// The conflict being settled.
    fn at(&self, cx: &App) -> Stop {
        let editor = self.files.get(self.shown).map(|file| file.editor.read(cx));
        Stop {
            file: self.shown,
            conflict: editor.and_then(|it| it.current_conflict()).unwrap_or(0),
        }
    }

    /// Steps to the conflict to answer next, or back to the one before. With none left to answer,
    /// a step forward goes nowhere, so Space held down never commits.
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
        self.turn_to(stop.file);
        self.arriving = false;
        self.mark(stop, cx);
        cx.notify();
    }

    fn step_forward(&mut self, _: &StepForward, _: &mut Window, cx: &mut Context<Self>) {
        self.step(ConflictStep::Next, cx);
    }

    fn step_back(&mut self, _: &StepBack, _: &mut Window, cx: &mut Context<Self>) {
        self.step(ConflictStep::Previous, cx);
    }

    /// Esc takes back the question Abort asks first, then stops typing, and then goes back to the
    /// project.
    fn leave(&mut self, _: &Leave, window: &mut Window, cx: &mut Context<Self>) {
        if self.disarm_abort(cx) {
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

    /// Puts the cursor on `line` of the result, counted from zero, and focuses it, as the palette's
    /// `line:` does.
    pub fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor().filter(|_| !self.is_ending(cx));
        if let Some(editor) = editor.cloned() {
            editor.update(cx, |editor, cx| editor.go_to_line(line, window, cx));
            window.focus(&editor.focus_handle(cx), cx);
        }
    }

    /// The editor of the file that shows.
    pub fn editor(&self) -> Option<&Entity<Editor>> {
        self.files.get(self.shown).map(|file| &file.editor)
    }

    /// The path of the file that shows.
    pub fn shown_path(&self) -> Option<&Path> {
        self.files.get(self.shown).map(|file| file.path.as_path())
    }
}

/// Which file to read next: the `shown` one, or else the first that hasn't been.
fn first_unread(files: &[ConflictFile], shown: usize) -> Option<usize> {
    let unread = |&at: &usize| files.get(at).is_some_and(|file| file.opened.is_none());
    Some(shown)
        .filter(unread)
        .or_else(|| (0..files.len()).find(unread))
}

impl Render for ConflictScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
