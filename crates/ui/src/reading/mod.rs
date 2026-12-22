//! Reads a set of changed files from top to bottom, such as a pull request's or a commit's: every
//! file's changes in one scroll that Space steps through, beside a list of the files that
//! follows along. Comments go on its lines, and a list has all of them.

mod cards;
mod comments;
mod comments_list;
mod dropped;
mod files_list;
mod geometry;
mod lines;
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
mod snippet;
mod step_bar;
mod steps;
mod subject;
mod writing;

use std::{cell::Cell, ops::Range, path::PathBuf, rc::Rc};

use components::{Button, FadeText, SmoothScroll, draw_again};
use gpui::{
    App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, Pixels, Subscription, Task,
    Window, actions, canvas, div, prelude::*, relative,
};
use model::{ReviewThread, SyntaxViewport};
use theme::{ActiveTheme, Typeset, dp};

use self::{
    cards::CardHeights,
    comments::{CommentId, Comments},
    comments_list::CommentsList,
    dropped::Dropped,
    files_list::FilesList,
    geometry::Geometry,
    lines::Lines,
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
    view_callback,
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
        UndoDrop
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
        key_binding("enter", GoToLines, page, cx),
        key_binding("secondary-z", UndoDrop, page, cx),
        key_binding("secondary-enter", AddComment, Some(WRITING), cx),
        key_binding("alt-up", TakeLineAbove, Some(WRITING), cx),
        key_binding("alt-down", TakeLineBelow, Some(WRITING), cx),
    ]);
}

/// Asks for these comments to be sent to the pull request.
pub(crate) struct SendComments(pub Vec<CommentId>);

pub(crate) struct ReadingView {
    subject: Subject,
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
    scroll: SmoothScroll,
    /// Where the page was scrolled to in the last frame.
    scrolled: Pixels,
    /// Counts what's on screen as read once it's been there a while.
    reading: Option<Task<()>>,
    viewport: SyntaxViewport,
    /// The files whose lines were colored for the last frame.
    colored: Range<usize>,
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
    _documents: Vec<Subscription>,
    _find: Subscription,
}

impl EventEmitter<SendComments> for ReadingView {}

impl ReadingView {
    pub fn new(
        subject: Subject,
        mut files: Vec<ReadFile>,
        threads: Vec<ReviewThread>,
        cx: &mut Context<Self>,
    ) -> Self {
        outline::sort(&mut files, |file| &file.change.path);
        let paths: Vec<PathBuf> = files.iter().map(|file| file.change.path.clone()).collect();
        let documents = files.iter().enumerate().filter_map(|(index, file)| {
            let document = file.document.as_ref()?;
            Some(cx.observe(document, move |this: &mut Self, document, cx| {
                if this.files[index].lines_from != Some(document.read(cx).lines_stamp()) {
                    this.update_file(index, cx);
                    this.progress = Progress::new(&this.lines, this.files.len());
                }
                cx.notify();
            }))
        });
        let documents = documents.collect();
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
            scroll: SmoothScroll::new(),
            scrolled: Pixels::ZERO,
            reading: None,
            viewport: SyntaxViewport::default(),
            colored: 0..0,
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
            _documents: documents,
            _find: typed,
        };
        view.pick_change(0);
        view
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
        let page = self.page(window, cx);
        let list = self.files_panel(window, cx);
        let colors = &cx.theme().colors;
        let density = cx.density();
        let progress = div().flex_none().h(dp(4.)).bg(colors.border).child(
            div()
                .h_full()
                .w(relative(self.progress.share()))
                .bg(colors.text_strong),
        );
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
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(colors.surface_app)
            .font_family(cx.theme().fonts.ui.clone())
            .text_color(colors.text)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(density.row_height + dp(10.))
                    .pl(density.row_padding)
                    .pr_2()
                    .typeset(density.body)
                    .text_color(colors.text_muted)
                    .child(div().flex_1().min_w_0().child(
                        FadeText::new(self.subject.title()).background(|colors| colors.surface_app),
                    ))
                    .children((!self.files.is_empty()).then(|| {
                        Button::new("comments", format!("Comments {}", self.waiting()))
                            .on_click(view_callback(cx, Self::toggle_comments))
                    })),
            )
            .map(|view| match self.files.is_empty() {
                true => view.child(nothing_changed(cx)),
                false => view.child(progress).child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .w(PANEL)
                                .bg(colors.surface_panel)
                                .border_r_1()
                                .border_color(colors.border_subtle)
                                .child(list),
                        )
                        .child(page),
                ),
            })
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
