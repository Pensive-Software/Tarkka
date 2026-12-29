//! Reads a set of changed files from top to bottom, such as a pull request's or a commit's, in one
//! scroll that Space steps through.

mod all_unsent;
mod blocked;
mod cards;
mod comments;
mod comments_list;
mod conversation;
mod dropped;
mod far;
mod file_title;
mod files_list;
mod folded_list;
mod follow;
mod geometry;
mod lines;
mod loading;
mod measure;
#[cfg(feature = "mocks")]
pub(crate) mod mocks;
mod moving;
mod new_commits;
mod overview;
mod page;
mod page_file;
mod paging;
mod picking;
mod prompt;
mod pull_request;
mod replying;
mod resolving;
mod retry;
mod review;
mod saving;
mod snippet;
mod status;
mod step_bar;
mod steps;
mod subject;
mod tab;
mod texts;
mod thread_state;
mod title_row;
mod unsent;
mod waiting_replies;
mod writing;

use std::{
    cell::Cell,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use components::{SmoothScroll, draw_again};
use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, SharedString,
    Subscription, Task, WeakEntity, Window, actions, canvas, div, prelude::*,
};
use model::{Document, Projects, ReviewThread, Source, SyntaxViewport, list_order};
use theme::ActiveTheme;

pub(crate) use self::{
    all_unsent::{all_unsent, commented_place, prompt_for},
    page_file::ReadFile,
    subject::Subject,
};
use self::{
    comments::Comments,
    comments_list::CommentsList,
    dropped::Dropped,
    files_list::FilesList,
    geometry::Geometry,
    lines::Lines,
    loading::Loading,
    measure::Measured,
    moving::Wanted,
    overview::Overview,
    page_file::PageFile,
    picking::{Drag, Pick, PickedBy},
    pull_request::Reader,
    replying::Replying,
    retry::Retry,
    review::Reviewing,
    unsent::Keeping,
    writing::Writing,
};
use crate::{
    key_binding,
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
        WriteReply,
        AddComment,
        TakeLineAbove,
        TakeLineBelow,
        PageUp,
        PageDown,
        GoToTop,
        GoToEnd,
        ToggleIncluded,
        ToggleResolved,
        GoToLines,
        UndoDrop,
        StageFile,
        WriteReview,
        SendReview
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
        key_binding("pageup", PageUp, page, cx),
        key_binding("pagedown", PageDown, page, cx),
        key_binding("home", GoToTop, page, cx),
        key_binding("end", GoToEnd, page, cx),
        key_binding("c", WriteComment, page, cx),
        key_binding("x", ToggleIncluded, page, cx),
        key_binding("a", WriteReply, page, cx),
        key_binding("e", ToggleResolved, page, cx),
        key_binding("s", StageFile, page, cx),
        key_binding("r", WriteReview, page, cx),
        key_binding("secondary-enter", SendReview, Some(CONTEXT), cx),
        key_binding("enter", GoToLines, page, cx),
        key_binding("secondary-z", UndoDrop, page, cx),
        key_binding("secondary-enter", AddComment, Some(WRITING), cx),
        key_binding("alt-up", TakeLineAbove, Some(WRITING), cx),
        key_binding("alt-down", TakeLineBelow, Some(WRITING), cx),
    ]);
}

#[derive(Clone, Debug)]
pub(crate) enum ReadingEvent {
    /// Unstages the file once it's fully staged.
    ToggleStaged(PathBuf),
    /// Opens the file on its own, to edit it.
    Open(PathBuf),
    /// Goes to the conflict screen, at the file.
    ResolvePicked(PathBuf),
    /// Some or all of the files failed. Answer it with [`ReadingView::read`].
    ReadAgain,
    /// Another file is the one being read.
    Moved,
    /// A file's lines came on screen.
    Shown(Entity<Document>),
    /// Goes back to the place the page was opened from.
    Left,
}

pub(crate) struct ReadingView {
    subject: Subject,
    /// Set for a pull request that reads itself.
    reader: Option<Reader>,
    /// `None` when its comments go with it.
    keeping: Option<Keeping>,
    /// Over the files of a pull request.
    overview: Option<Overview>,
    projects: Entity<Projects>,
    loading: Loading,
    /// Shows the spinner of the wait that started last.
    slow: Task<()>,
    /// Waits for the files that take the place of the ones on the page.
    incoming: Option<Task<()>>,
    retry: Retry,
    /// What the view is in lists the files beside it, so it has no list of its own.
    listed_beside: bool,
    /// The place it was opened from, to go back to.
    came_from: Option<SharedString>,
    files: Vec<PageFile>,
    list: FilesList,
    lines: Lines,
    geometry: Geometry,
    /// What `geometry` was worked out from. `None` when it has to be again.
    measured: Option<Measured>,
    /// Where the page was painted last.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The change being read.
    current: usize,
    /// Set when a document changed since the page was laid out.
    following: bool,
    /// The focus of a field that closed by itself, which the page takes back if the field still has
    /// it.
    put_away: Option<FocusHandle>,
    /// Set when `current` was stepped to, which it stays until the page is scrolled some other way.
    pinned: bool,
    /// The file to go to once it's on the page and laid out.
    wanted: Option<Wanted>,
    /// The row to keep in place and where its top was, once what's above it has other rows.
    held: Option<(usize, Pixels)>,
    scroll: SmoothScroll,
    viewport: SyntaxViewport,
    /// Their lines were colored for the last frame.
    colored: Vec<WeakEntity<Document>>,
    hovered_title: Option<usize>,
    find: Entity<TextInput>,
    keys_open: bool,
    comments: Comments,
    comment_list: CommentsList,
    /// A comment would go on these lines.
    pick: Option<Pick>,
    picked_by: PickedBy,
    drag: Option<Drag>,
    writing: Option<Writing>,
    replying: Replying,
    reviewing: Reviewing,
    dropped: Dropped,
    focus_handle: FocusHandle,
    _find: Subscription,
}

impl EventEmitter<ReadingEvent> for ReadingView {}

impl ReadingView {
    pub fn new(
        subject: Subject,
        mut files: Vec<ReadFile>,
        threads: Vec<ReviewThread>,
        projects: Entity<Projects>,
        cx: &mut Context<Self>,
    ) -> Self {
        files.sort_by_cached_key(|file| list_order(&file.change.path));
        let paths: Vec<PathBuf> = files.iter().map(|file| file.change.path.clone()).collect();
        let files = files.into_iter().map(|file| PageFile::new(file, cx));
        let files = files.collect();
        let find = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Find a file", cx);
            input
        });
        let typed = cx.subscribe(&find, |this, _, _: &Changed, cx| {
            this.list.find_again();
            cx.notify();
        });
        let list = FilesList::new(paths, files_list::layout(&subject, cx));
        let mut view = Self {
            subject,
            reader: None,
            keeping: None,
            overview: None,
            projects,
            slow: Task::ready(()),
            loading: Loading::Done {
                after_spinner: false,
            },
            incoming: None,
            retry: Retry::default(),
            listed_beside: false,
            came_from: None,
            list,
            files,
            lines: Lines::default(),
            geometry: Geometry::default(),
            measured: None,
            bounds: Rc::default(),
            current: 0,
            following: false,
            put_away: None,
            pinned: true,
            wanted: None,
            held: None,
            scroll: SmoothScroll::new(),
            viewport: SyntaxViewport::default(),
            colored: Vec::new(),
            hovered_title: None,
            find,
            keys_open: false,
            comments: Comments::default(),
            comment_list: CommentsList::default(),
            pick: None,
            picked_by: PickedBy::default(),
            drag: None,
            writing: None,
            replying: Replying::default(),
            reviewing: Reviewing::default(),
            dropped: Dropped::default(),
            focus_handle: cx.focus_handle(),
            _find: typed,
        };
        view.add_threads(threads, cx);
        view.pick_change(0);
        view
    }

    fn add_threads(&mut self, threads: Vec<ReviewThread>, cx: &App) {
        for thread in threads {
            let file = self.reveal_thread(&thread, cx);
            self.comments.add_thread(file, thread);
        }
        self.lay_out();
    }

    fn file_at(&self, path: &Path) -> Option<usize> {
        let mut files = self.files.iter();
        files.position(|file| file.file.change.path == path)
    }

    /// Opens the folds its lines are in, unless it's resolved. Returns the file it's on.
    fn reveal_thread(&mut self, thread: &ReviewThread, cx: &App) -> Option<usize> {
        let file = self.file_at(&thread.path)?;
        if !thread.resolved {
            self.files[file].reveal_place(&thread.place, cx);
        }
        Some(file)
    }

    /// Leaves out its own list of the files, for a view beside one that has them.
    pub fn listed_beside(mut self) -> Self {
        self.listed_beside = true;
        self
    }

    /// Offers a way back to `place`, which sends [`ReadingEvent::Left`].
    pub fn came_from(&mut self, place: SharedString, cx: &mut Context<Self>) {
        if self.came_from.as_ref() != Some(&place) {
            self.came_from = Some(place);
            cx.notify();
        }
    }

    /// `None` for a pull request until Git has said what it changes.
    pub fn source(&self) -> Option<Source> {
        self.subject.source()
    }

    /// Counts one that's still being written.
    pub fn has_unsent(&self, cx: &App) -> bool {
        let writing = self.writing.as_ref();
        self.comments.unsent().next().is_some() || writing.is_some_and(|it| it.has_unsent(cx))
    }

    /// The path of the file being read. `None` on a pull request's overview.
    pub fn reading(&self) -> Option<&Path> {
        let file = self.files.get(self.current_file()?)?;
        Some(&file.file.change.path)
    }

    /// Call it when what goes under the lines changed.
    fn lay_out(&mut self) {
        let under = self.comments.rows().chain(self.writing_row());
        self.lines = Lines::new(self.files.iter().map(|file| &file.body), under);
        self.comments.put_in_order(&self.lines);
        self.current = (self.current).min(self.lines.changes.len().saturating_sub(1));
        self.measured = None;
    }

    fn reveal(&mut self, file: usize, lines: Range<usize>, cx: &mut Context<Self>) {
        self.files[file].revealed.push(lines);
        self.follow_documents(cx);
        self.files[file].update_body(cx);
        self.lay_out();
        self.pinned = true;
        cx.notify();
    }

    /// `None` while the overview is being read.
    fn current_file(&self) -> Option<usize> {
        let change = self.lines.changes.get(self.current);
        (!self.reads_overview()).then(|| change.map_or(0, |change| change.file))
    }

    fn scroll_top(&self) -> Pixels {
        -self.scroll.handle().offset().y
    }

    fn show_keys(&mut self, _: &ShowKeys, window: &mut Window, cx: &mut Context<Self>) {
        self.close_list_over_page(window, cx);
        self.keys_open = !self.keys_open;
        cx.notify();
    }

    fn find_file(&mut self, _: &FindFile, window: &mut Window, cx: &mut Context<Self>) {
        if self.listed_beside {
            return cx.propagate();
        }
        window.focus(&self.find.focus_handle(cx), cx);
    }

    /// Whether [`Self::dismiss`] has something to close before it leaves the page.
    fn has_something_open(&self, window: &Window, cx: &App) -> bool {
        self.keys_open
            || self.find.focus_handle(cx).is_focused(window)
            || self.list.open
            || self.focused_reply_box(window, cx).is_some()
            || self.comment_list.is_open()
            || self.reviewing.is_open()
            || self.escape_cancels_writing()
            || self.is_finding(cx)
    }

    /// Closes one thing at a time, in this order:
    ///
    /// 1. the list of keys
    /// 2. the file search that has focus, or the list of files that's over the page
    /// 3. the reply box that has focus
    /// 4. the comments list, or the review form
    /// 5. the comment that's being written
    /// 6. what a search left in the list of files
    /// 7. the page itself, if there's a place to go back to
    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        let finding = self.find.focus_handle(cx).is_focused(window);
        if self.keys_open {
            self.keys_open = false;
        } else if finding || self.list.open {
            self.close_list(window, cx);
        } else if let Some(id) = self.focused_reply_box(window, cx) {
            self.cancel_reply(id, window, cx);
        } else if self.comment_list.is_open() {
            self.close_comments(true, window, cx);
        } else if self.reviewing.is_open() {
            self.close_review(cx);
        } else if self.escape_cancels_writing() {
            self.cancel_writing(window, cx);
        } else if self.is_finding(cx) {
            self.stop_finding(cx);
        } else if self.came_from.is_some() {
            cx.emit(ReadingEvent::Left);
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
        self.follow_documents(cx);
        self.fold_list(window, cx);
        if let Some(was) = self.put_away.take()
            && was.is_focused(window)
        {
            window.focus(&self.focus_handle, cx);
        }
        self.color_comments(cx);
        self.measure_cards(window, cx);
        self.measure_writing(window, cx);
        self.measure_overview(window, cx);
        self.measure(window, cx);
        if self.scroll_ready() {
            self.go_to_wanted(window, cx);
        } else if self.measured.is_some() && self.wanted.is_some() {
            draw_again(window);
        }
        self.track(window, cx);
        self.follow_writing(window, cx);
        self.scroll_to_reply_box(window, cx);
        self.keep_pick_in_view(window, cx);
        let title = self.title_row(window, cx);
        let under_title = self.under_title(window, cx);
        let content = match self.instead_of_page(window, cx) {
            Some(instead) => instead,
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
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::go_to_top))
            .on_action(cx.listener(Self::go_to_end))
            .on_action(cx.listener(Self::write_comment))
            .on_action(cx.listener(Self::toggle_included))
            .on_action(cx.listener(Self::reply_to_chosen))
            .on_action(cx.listener(Self::toggle_resolved))
            .on_action(cx.listener(Self::go_to_lines))
            .on_action(cx.listener(Self::undo_drop))
            .on_action(cx.listener(Self::stage_file))
            .on_action(cx.listener(Self::write_review))
            .on_action(cx.listener(Self::send_review))
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(colors.surface_app)
            .font_family(cx.theme().fonts.ui.clone())
            .text_color(colors.text)
            .child(title)
            .children(under_title)
            .child(content)
    }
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
