//! Reads a set of changed files from top to bottom, such as a pull request's or a commit's: every
//! file's changes in one scroll that Space steps through, beside a list of the files that
//! follows along.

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
mod progress;
mod step_bar;
mod steps;

use std::{cell::Cell, ops::Range, path::PathBuf, rc::Rc};

use components::{FadeText, draw_again};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, Pixels, SharedString, Subscription, Task,
    Window, actions, canvas, div, prelude::*, relative,
};
use model::SyntaxViewport;
use theme::{ActiveTheme, Typeset, dp};

pub(crate) use self::page_file::ReadFile;
use self::{
    files_list::FilesList, geometry::Geometry, lines::Lines, measure::Measured,
    page_file::PageFile, progress::Progress,
};
use crate::{
    PANEL, key_binding,
    smooth_scroll::SmoothScroll,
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
        OpenMatch
    ]
);

const CONTEXT: &str = "Reading";
/// While a file is being looked for, whose field takes the keys that type.
const FINDING: &str = "ReadingFind";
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
    ]);
}

pub(crate) struct ReadingView {
    /// What's being read, such as a pull request's number and name.
    title: SharedString,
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
    focus_handle: FocusHandle,
    /// What a mock does once the page is laid out.
    #[cfg(feature = "mocks")]
    then: Option<fn(&mut Self, &mut Window, &mut Context<Self>)>,
    _documents: Vec<Subscription>,
    _find: Subscription,
}

impl ReadingView {
    pub fn new(
        title: impl Into<SharedString>,
        mut files: Vec<ReadFile>,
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
        let files: Vec<_> = files
            .into_iter()
            .map(|file| PageFile::new(file, cx))
            .collect();
        let lines = Lines::new(files.iter().map(|file| &file.body));
        let find = cx.new(|cx| {
            let mut input = TextInput::new(cx);
            input.set_placeholder("Find a file", cx);
            input
        });
        let typed = cx.subscribe(&find, |this, _, _: &Changed, cx| {
            this.list.find_again();
            cx.notify();
        });
        Self {
            title: title.into(),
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
            focus_handle: cx.focus_handle(),
            #[cfg(feature = "mocks")]
            then: None,
            _documents: documents,
            _find: typed,
        }
    }

    /// Lays `file`'s lines out again and measures the page. The change being read stays, unless
    /// there are fewer than there were.
    fn update_file(&mut self, file: usize, cx: &App) {
        self.files[file].update_body(cx);
        self.lines = Lines::new(self.files.iter().map(|file| &file.body));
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

    /// Closes the keys, then the search.
    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        let finding = self.find.focus_handle(cx).is_focused(window);
        if self.keys_open {
            self.keys_open = false;
        } else if finding || self.is_finding(cx) {
            self.stop_finding(cx);
            window.focus(&self.focus_handle, cx);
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
                    .child(
                        FadeText::new(self.title.clone()).background(|colors| colors.surface_app),
                    ),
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
