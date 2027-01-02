//! Reads a set of changed files from top to bottom, such as a pull request's or a commit's, in one
//! scroll that Space steps through.

mod all_unsent;
mod blame;
mod blocked;
mod cards;
mod checks;
mod comments;
mod comments_list;
mod conversation;
mod defining;
mod dismissing;
mod dropped;
mod facts;
mod far;
mod file_title;
mod files_list;
mod folded_list;
mod follow;
mod geometry;
mod hovering;
mod image_gallery;
mod images;
mod line_menu;
mod lines;
mod loading;
mod measure;
mod merging;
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
mod stack;
mod standing;
mod stands;
mod step_bar;
mod steps;
mod subject;
mod submitting;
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
    App, Bounds, Context, ElementId, Entity, EventEmitter, FocusHandle, Focusable, Pixels,
    SharedString, Subscription, Task, WeakEntity, Window, actions, canvas, div, prelude::*,
};
use model::{
    Document, FileKey, Projects, PullRequestSummary, ReviewThread, Source, SyntaxViewport,
    list_order,
};
use theme::ActiveTheme;

pub(crate) use self::{
    all_unsent::{all_unsent, commented_place, prompt_for},
    page_file::ReadFile,
    stack::Stack,
    subject::Subject,
};
use self::{
    blame::PageBlame,
    comments::Comments,
    comments_list::CommentsList,
    defining::Link,
    dropped::Dropped,
    files_list::FilesList,
    geometry::Geometry,
    images::PageImages,
    lines::Lines,
    loading::Loading,
    measure::Measured,
    merging::MERGING,
    moving::Wanted,
    page_file::PageFile,
    picking::{Drag, Pick, PickedBy},
    pull_request::PullRequestPage,
    retry::Retry,
    unsent::Keeping,
    writing::Writing,
};
use crate::{
    blame::OpenBlamed,
    editor::{HoverState, PaintedLines},
    key_binding,
    popover::Popover,
    text_editing::Copy,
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
        StackUp,
        StackDown,
        WriteReview,
        OpenMerge,
        OtherPart,
        Submit
    ]
);

const CONTEXT: &str = "Reading";
/// While a file is being looked for, whose field takes the keys that type.
const FINDING: &str = "ReadingFind";
/// While a comment is being written, whose field takes the keys that type.
const WRITING: &str = "ReadingWriting";

pub(crate) fn bind_keys(cx: &mut App) {
    let page = "Reading && !TextInput && !Menu";
    let lines = format!("{page} && !{MERGING}");
    let page = Some(page);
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
        key_binding("secondary-c", Copy, Some(&lines), cx),
        key_binding("x", ToggleIncluded, page, cx),
        key_binding("a", WriteReply, page, cx),
        key_binding("e", ToggleResolved, page, cx),
        key_binding("s", StageFile, page, cx),
        key_binding("]", StackUp, page, cx),
        key_binding("[", StackDown, page, cx),
        key_binding("r", WriteReview, page, cx),
        key_binding("m", OpenMerge, page, cx),
        key_binding("tab", OtherPart, Some(MERGING), cx),
        key_binding("shift-tab", OtherPart, Some(MERGING), cx),
        key_binding("secondary-enter", Submit, Some(CONTEXT), cx),
        key_binding("enter", GoToLines, page, cx),
        key_binding("secondary-z", UndoDrop, page, cx),
        key_binding("secondary-enter", AddComment, Some(WRITING), cx),
        key_binding("alt-up", TakeLineAbove, Some(WRITING), cx),
        key_binding("alt-down", TakeLineBelow, Some(WRITING), cx),
    ]);
    image_gallery::bind_keys(cx);
}

#[derive(Clone, Debug)]
pub(crate) enum ReadingEvent {
    /// Unstages the file once it's fully staged.
    ToggleStaged(PathBuf),
    /// Opens the file on its own, to edit it.
    Open(PathBuf),
    /// Goes to the conflict screen, at the file.
    ResolvePicked(PathBuf),
    /// Some or all of the files failed. Answer it with [`ReadingView::read`] or
    /// [`ReadingView::read_commit`].
    ReadAgain,
    /// Another file is the one being read.
    Moved,
    /// A file's lines came on screen.
    Shown(Entity<Document>),
    /// Goes back to the place the page was opened from.
    Left,
    OpenBlamed(OpenBlamed),
    /// Goes to another pull request in the stack.
    OpenStacked(Box<PullRequestSummary>),
    /// Opens a file the page doesn't have, at a byte of its text where something is defined.
    OpenDefinition(FileKey, usize),
}

pub(crate) struct ReadingView {
    subject: Subject,
    pull_request: Option<PullRequestPage>,
    /// `None` when its comments go with it.
    keeping: Option<Keeping>,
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
    /// Differs each time the page is laid out. The pointer can act on the last frame just after
    /// that, so a handler that knows a row or file by its place checks this first.
    layout: usize,
    geometry: Geometry,
    /// What `geometry` was worked out from. `None` when it has to be again.
    measured: Option<Measured>,
    /// Where the page was painted last.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The change being read.
    current: usize,
    /// Set when a document changed since the page was laid out.
    following: bool,
    /// The focus of a field or form that closed by itself, which the page takes back if it's still
    /// there.
    put_away: Option<FocusHandle>,
    /// Set when `current` was stepped to, which it stays until the page is scrolled some other way.
    pinned: bool,
    /// The file to go to once it's on the page and laid out.
    wanted: Option<Wanted>,
    /// The row to keep in place and where its top was, once what's above it has other rows.
    held: Option<(usize, Pixels)>,
    scroll: SmoothScroll,
    images: Option<Rc<PageImages>>,
    viewport: SyntaxViewport,
    /// Their lines were colored for the last frame.
    colored: Vec<WeakEntity<Document>>,
    hovered_title: Option<PathBuf>,
    find: Entity<TextInput>,
    keys_open: bool,
    /// Whether what's open over the page closes on the release.
    pressed_outside: bool,
    /// `None` for a page that never says who last changed its lines.
    blame: Option<PageBlame>,
    /// The symbol the pointer rests on.
    hover: Option<HoverState>,
    /// Where it finds that.
    painted: PaintedLines,
    /// The word a Ctrl click goes to the definition of.
    link: Option<Link>,
    /// Finds the one that was clicked last.
    defining: Option<Task<()>>,
    comments: Comments,
    comment_list: CommentsList,
    /// A comment would go on these lines.
    pick: Option<Pick>,
    picked_by: PickedBy,
    drag: Option<Drag>,
    line_menu: Popover<line_menu::LineMenu>,
    writing: Option<Writing>,
    dropped: Dropped,
    more: Popover<standing::More>,
    confirm: Popover<standing::Confirm>,
    gallery: Popover<image_gallery::Shown>,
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
            pull_request: None,
            keeping: None,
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
            layout: 0,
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
            images: None,
            viewport: SyntaxViewport::default(),
            colored: Vec::new(),
            hovered_title: None,
            find,
            keys_open: false,
            pressed_outside: false,
            blame: None,
            hover: None,
            painted: PaintedLines::default(),
            link: None,
            defining: None,
            comments: Comments::default(),
            comment_list: CommentsList::default(),
            pick: None,
            picked_by: PickedBy::default(),
            drag: None,
            line_menu: Popover::default(),
            writing: None,
            dropped: Dropped::default(),
            more: Popover::default(),
            confirm: Popover::default(),
            gallery: Popover::default(),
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
        self.layout += 1;
        self.hover = None;
        self.link = None;
        self.comments.put_in_order(&self.lines);
        self.current = (self.current).min(self.lines.changes.len().saturating_sub(1));
        self.measured = None;
        if let Some(blame) = &mut self.blame {
            blame.moved = true;
        }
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
}

impl Focusable for ReadingView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ReadingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_documents(cx);
        self.follow_confirm(window, cx);
        self.follow_merging(window, cx);
        self.fold_list(window, cx);
        if let Some(was) = self.put_away.take()
            && was.contains_focused(window, cx)
        {
            window.focus(&self.focus_handle, cx);
        }
        self.color_comments(cx);
        self.follow_images(window);
        self.follow_gallery(window, cx);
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
            .on_action(cx.listener(Self::copy_picked))
            .on_action(cx.listener(Self::toggle_included))
            .on_action(cx.listener(Self::reply_to_chosen))
            .on_action(cx.listener(Self::toggle_resolved))
            .on_action(cx.listener(Self::go_to_lines))
            .on_action(cx.listener(Self::undo_drop))
            .on_action(cx.listener(Self::stage_file))
            .on_action(cx.listener(Self::stack_up))
            .on_action(cx.listener(Self::stack_down))
            .on_action(cx.listener(Self::write_review))
            .on_action(cx.listener(Self::open_merge))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::previous_image))
            .on_action(cx.listener(Self::next_image))
            .on_modifiers_changed(cx.listener(Self::on_modifiers_changed))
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
            .children(self.confirm_dialog(window, cx))
            .children(self.image_gallery(window, cx))
            .children(self.render_line_menu(cx))
    }
}

/// A press and a release are on the same control when its id is the same, so an id that had the file's
/// place could belong to another file by the release.
fn file_id(path: &Path) -> ElementId {
    ElementId::Path(path.into())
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
