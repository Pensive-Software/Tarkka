//! Reads a set of changed files from top to bottom, such as a pull request's or a commit's: every
//! file's changes in one scroll that Space steps through, beside a list of the files that
//! follows along. Comments go on its lines, and a list has all of them.

mod blocked;
mod cards;
mod comments;
mod comments_list;
mod dropped;
mod file_title;
mod files_list;
mod geometry;
mod lines;
mod loading;
mod measure;
#[cfg(feature = "mocks")]
pub(crate) mod mocks;
mod moving;
mod outline;
mod page;
mod page_file;
mod picking;
mod progress;
mod prompt;
mod reread;
mod room;
mod snippet;
mod step_bar;
mod steps;
mod subject;
mod tab;
mod title_row;
mod writing;

use std::{
    cell::Cell,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use components::{SmoothScroll, draw_again};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels,
    Subscription, Task, Window, actions, canvas, div, prelude::*, relative,
};
use model::{FileChange, ReviewThread, SyntaxViewport};
use theme::{ActiveTheme, Typeset, dp};

use self::{
    cards::CardHeights,
    comments::{CommentId, Comments},
    comments_list::CommentsList,
    dropped::Dropped,
    files_list::FilesList,
    geometry::Geometry,
    lines::Lines,
    loading::Loading,
    measure::Measured,
    page_file::PageFile,
    picking::{Drag, Pick, PickedBy},
    progress::Progress,
    writing::Writing,
};
pub(crate) use self::{page_file::ReadFile, subject::Subject};
use crate::{
    PANEL, key_binding,
    text_input::{Changed, TextInput},
};

actions!(
    reading,
    [
        StepForward,
        StepBack,
        FindFile,
        ShowKeys,
        Dismiss,
        PreviousMatch,
        NextMatch,
        OpenMatch,
        PickUp,
        PickDown,
        PickMoreUp,
        PickMoreDown,
        WriteComment,
        AddComment,
        TakeLineAbove,
        TakeLineBelow,
        ToggleIncluded,
        GoToLines,
        UndoDrop,
        StageFile
    ]
);

const CONTEXT: &str = "Reading";
/// While a file is being looked for, whose field takes the keys that type.
const FINDING: &str = "ReadingFind";
/// While a comment is being written, whose field takes the keys that type.
const WRITING: &str = "ReadingWriting";

pub(crate) fn bind_keys(cx: &mut App) {
    let page = Some("Reading && !TextInput");
    cx.bind_keys([
        key_binding("space", StepForward, page, cx),
        key_binding("shift-space", StepBack, page, cx),
        key_binding("?", ShowKeys, page, cx),
        key_binding("secondary-p", FindFile, Some(CONTEXT), cx),
        key_binding("escape", Dismiss, Some(CONTEXT), cx),
        key_binding("up", PreviousMatch, Some(FINDING), cx),
        key_binding("down", NextMatch, Some(FINDING), cx),
        key_binding("enter", OpenMatch, Some(FINDING), cx),
        key_binding("up", PickUp, page, cx),
        key_binding("down", PickDown, page, cx),
        key_binding("shift-up", PickMoreUp, page, cx),
        key_binding("shift-down", PickMoreDown, page, cx),
        key_binding("c", WriteComment, page, cx),
        key_binding("x", ToggleIncluded, page, cx),
        key_binding("s", StageFile, page, cx),
        key_binding("enter", GoToLines, page, cx),
        key_binding("secondary-z", UndoDrop, page, cx),
        key_binding("secondary-enter", AddComment, Some(WRITING), cx),
        key_binding("alt-up", TakeLineAbove, Some(WRITING), cx),
        key_binding("alt-down", TakeLineBelow, Some(WRITING), cx),
    ]);
}

/// Asks for these comments to be sent to the pull request.
pub(crate) struct SendComments(pub Vec<CommentId>);

/// What the page asks of what it's in.
#[derive(Clone, Debug)]
pub(crate) enum ReadingEvent {
    /// Stage all of a file, or unstage it once it's fully staged.
    ToggleStaged(PathBuf),
    /// Open a file on its own, to edit it or to resolve its conflicts.
    Open(PathBuf),
    /// Read a file that failed again, for [`ReadingView::replace_file`].
    ReadAgain(PathBuf),
    /// Read all of them again, after none could be.
    ReadAllAgain,
}

pub(crate) struct ReadingView {
    subject: Subject,
    loading: Loading,
    /// Whether what it's in lists the files beside it, so it has no list of its own.
    listed_beside: bool,
    files: Vec<PageFile>,
    list: FilesList,
    lines: Lines,
    geometry: Geometry,
    /// What `geometry` was worked out from. `None` when it has to be again.
    measured: Option<Measured>,
    /// Where the page was painted last.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    progress: Progress,
    /// The change being read.
    current: usize,
    /// Whether `current` was stepped to, which it stays until the page is scrolled some other way.
    pinned: bool,
    /// Where to scroll once the page is laid out.
    pending: Option<Pixels>,
    /// The row to keep at the top and how far past it the page is, once a file above it has other
    /// lines.
    held: Option<(usize, Pixels)>,
    scroll: SmoothScroll,
    /// Where the page was scrolled to in the last frame.
    scrolled: Pixels,
    /// Counts what's on screen as read once it's been there a while.
    reading: Option<Task<()>>,
    viewport: SyntaxViewport,
    /// The files whose lines were colored for the last frame.
    colored: Range<usize>,
    /// The file whose title the pointer is on.
    hovered_title: Option<usize>,
    find: Entity<TextInput>,
    keys_open: bool,
    comments: Comments,
    card_heights: CardHeights,
    comment_list: CommentsList,
    /// The lines a comment would go on.
    pick: Option<Pick>,
    picked_by: PickedBy,
    drag: Option<Drag>,
    writing: Option<Writing>,
    dropped: Dropped,
    focus_handle: FocusHandle,
    /// What a mock does once the page is laid out.
    #[cfg(feature = "mocks")]
    then: Option<fn(&mut Self, &mut Window, &mut Context<Self>)>,
    /// Follows the document of each file that has one.
    documents: Vec<Option<Subscription>>,
    _find: Subscription,
}

impl EventEmitter<SendComments> for ReadingView {}

impl EventEmitter<ReadingEvent> for ReadingView {}

impl ReadingView {
    pub fn new(
        subject: Subject,
        mut files: Vec<ReadFile>,
        threads: Vec<ReviewThread>,
        cx: &mut Context<Self>,
    ) -> Self {
        outline::sort(&mut files, |file| &file.change.path);
        Self::in_order(subject, files, threads, cx)
    }

    /// The view with `files` in the order they came.
    fn in_order(
        subject: Subject,
        files: Vec<ReadFile>,
        threads: Vec<ReviewThread>,
        cx: &mut Context<Self>,
    ) -> Self {
        let paths: Vec<PathBuf> = files.iter().map(|file| file.change.path.clone()).collect();
        let documents = files.iter().enumerate();
        let documents = documents
            .map(|(index, file)| Self::watch(index, file.document.as_ref(), cx))
            .collect();
        let mut files: Vec<_> = files
            .into_iter()
            .map(|file| PageFile::new(file, cx))
            .collect();
        let mut comments = Comments::default();
        for thread in threads {
            let file = paths.iter().position(|path| *path == thread.path);
            if let Some(file) = file.filter(|_| !thread.resolved) {
                files[file].reveal_thread(&thread, cx);
            }
            comments.add_thread(file, thread);
        }
        let lines = Lines::new(files.iter().map(|file| &file.body), comments.rows());
        comments.put_in_order(&lines);
        let find = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Find a file", cx);
            input
        });
        let typed = cx.subscribe(&find, |this, _, _: &Changed, cx| {
            this.list.find_again();
            cx.notify();
        });
        let mut view = Self {
            subject,
            loading: Loading::Done {
                after_spinner: false,
            },
            listed_beside: false,
            list: FilesList::new(&paths),
            progress: Progress::new(&lines, files.len()),
            files,
            lines,
            geometry: Geometry::default(),
            measured: None,
            bounds: Rc::default(),
            current: 0,
            pinned: true,
            pending: None,
            held: None,
            scroll: SmoothScroll::new(),
            scrolled: Pixels::ZERO,
            reading: None,
            viewport: SyntaxViewport::default(),
            colored: 0..0,
            hovered_title: None,
            find,
            keys_open: false,
            comments,
            card_heights: CardHeights::default(),
            comment_list: CommentsList::default(),
            pick: None,
            picked_by: PickedBy::default(),
            drag: None,
            writing: None,
            dropped: Dropped::default(),
            focus_handle: cx.focus_handle(),
            #[cfg(feature = "mocks")]
            then: None,
            documents,
            _find: typed,
        };
        view.pick_change(0);
        view
    }

    /// Leaves out its own list of the files, for a view beside one that has them.
    pub fn listed_beside(mut self) -> Self {
        self.listed_beside = true;
        self
    }

    /// Follows a file as it's staged or unstaged.
    pub fn set_change(&mut self, change: &FileChange, cx: &mut Context<Self>) {
        let mut files = self.files.iter_mut().map(|file| &mut file.file.change);
        if let Some(shown) = files.find(|shown| shown.path == change.path) {
            *shown = change.clone();
            cx.notify();
        }
    }

    /// The path of the file being read.
    pub fn reading(&self) -> Option<&Path> {
        let file = self.files.get(self.current_file())?;
        Some(&file.file.change.path)
    }

    /// Lays `file`'s lines out again and measures the page. The change being read stays, unless
    /// there are fewer than there were.
    fn update_file(&mut self, file: usize, cx: &App) {
        self.files[file].update_body(cx);
        self.comments.color_again(file);
        self.lay_out();
    }

    /// Puts the page together again, as when what goes under its lines changed.
    fn lay_out(&mut self) {
        let under = self.comments.rows().chain(self.writing_row());
        self.lines = Lines::new(self.files.iter().map(|file| &file.body), under);
        self.comments.put_in_order(&self.lines);
        self.current = (self.current).min(self.lines.changes.len().saturating_sub(1));
        self.measured = None;
    }

    /// Shows lines hidden in a fold of `file`.
    fn reveal(&mut self, file: usize, lines: Range<usize>, cx: &mut Context<Self>) {
        self.files[file].revealed.push(lines);
        self.update_file(file, cx);
        self.pinned = true;
        cx.notify();
    }

    /// The file being read.
    fn current_file(&self) -> usize {
        let change = self.lines.changes.get(self.current);
        change.map_or(0, |change| change.file)
    }

    /// How far the page is scrolled down.
    fn scroll_top(&self) -> Pixels {
        -self.scroll.handle().offset().y
    }

    fn show_keys(&mut self, _: &ShowKeys, _: &mut Window, cx: &mut Context<Self>) {
        self.keys_open = !self.keys_open;
        cx.notify();
    }

    fn find_file(&mut self, _: &FindFile, window: &mut Window, cx: &mut Context<Self>) {
        if self.listed_beside {
            return cx.propagate();
        }
        window.focus(&self.find.focus_handle(cx), cx);
    }

    /// Closes the keys, then the search while its field has focus, then the comments, then what's
    /// being written, then what a search left in the list.
    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        let finding = self.find.focus_handle(cx).is_focused(window);
        if self.keys_open {
            self.keys_open = false;
        } else if finding {
            self.stop_finding(cx);
            window.focus(&self.focus_handle, cx);
        } else if self.comment_list.is_open() {
            self.close_comments(true, window, cx);
        } else if self.writing.is_some() {
            self.cancel_writing(window, cx);
        } else if self.is_finding(cx) {
            self.stop_finding(cx);
        } else {
            cx.propagate();
        }
        cx.notify();
    }
}

impl Focusable for ReadingView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ReadingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.color_comments(cx);
        self.measure_cards(window, cx);
        self.measure(window, cx);
        if let Some(scroll) = self.pending.filter(|_| self.scroll_ready()) {
            self.pending = None;
            self.scroll.jump_to(-scroll);
        }
        #[cfg(feature = "mocks")]
        if self.scroll_ready()
            && let Some(then) = self.then.take()
        {
            then(self, window, cx);
        }
        self.track(window, cx);
        self.follow_writing(window, cx);
        self.keep_pick_in_view(window, cx);
        self.settle(window, cx);
        let title = self.title_row(window, cx);
        let content = match self.instead_of_files(cx) {
            Some(instead) => div()
                .flex()
                .flex_col()
                .flex_1()
                .child(self.progress_bar(cx))
                .child(instead)
                .into_any_element(),
            None if self.files.is_empty() => nothing_changed(cx).into_any_element(),
            None => self.files_and_page(window, cx),
        };
        let colors = &cx.theme().colors;
        div()
            .id("reading")
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::step_forward))
            .on_action(cx.listener(Self::step_back))
            .on_action(cx.listener(Self::show_keys))
            .on_action(cx.listener(Self::find_file))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::pick_up))
            .on_action(cx.listener(Self::pick_down))
            .on_action(cx.listener(Self::pick_more_up))
            .on_action(cx.listener(Self::pick_more_down))
            .on_action(cx.listener(Self::write_comment))
            .on_action(cx.listener(Self::toggle_included))
            .on_action(cx.listener(Self::go_to_lines))
            .on_action(cx.listener(Self::undo_drop))
            .on_action(cx.listener(Self::stage_file))
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(colors.surface_app)
            .font_family(cx.theme().fonts.ui.clone())
            .text_color(colors.text)
            .child(title)
            .child(content)
    }
}

impl ReadingView {
    /// The page with how much of it is read over it, beside its own list of files if it has one.
    fn files_and_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let page = self.page(window, cx);
        let list = (!self.listed_beside).then(|| self.files_panel(window, cx));
        let colors = &cx.theme().colors;
        let list = list.map(|list| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(PANEL)
                .bg(colors.surface_panel)
                .border_r_1()
                .border_color(colors.border_subtle)
                .child(list)
        });
        let files = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.progress_bar(cx))
            .child(div().flex().flex_1().min_h_0().children(list).child(page));
        self.arriving(files, "files-arriving")
    }

    fn progress_bar(&self, cx: &App) -> impl IntoElement + use<> {
        let colors = &cx.theme().colors;
        div().flex_none().h(dp(4.)).bg(colors.border).child(
            div()
                .h_full()
                .w(relative(self.progress.share()))
                .bg(colors.text_strong),
        )
    }
}

fn nothing_changed(cx: &App) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .typeset(cx.density().body)
        .text_color(cx.theme().colors.text_muted)
        .child("No files changed")
}

/// Notes where the element it fills is painted, and draws the view again when that changed.
fn noted_bounds(bounds: &Rc<Cell<Option<Bounds<Pixels>>>>) -> impl IntoElement + use<> {
    let bounds = bounds.clone();
    canvas(
        move |painted, window, _| {
            if bounds.replace(Some(painted)) != Some(painted) {
                draw_again(window);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests;
