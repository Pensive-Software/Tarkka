//! The list of changed files beside the page: a tree whose highlight slides to the file being
//! read as the page scrolls, and a field that finds a file by its path.

mod find;

use std::{cell::Cell, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use components::{FileNavHighlight, FileNavRow, NavPlace, SmoothScroll};
use gpui::{AnyElement, Bounds, Context, Div, ElementId, Pixels, Task, Window, div, prelude::*};
use model::FileStatus;
use theme::{ActiveTheme, Typeset};

use super::{
    FINDING, FindFile, NextMatch, PreviousMatch, ReadingView,
    lines::NoLines,
    noted_bounds,
    outline::{self, Entry, Folder, Toggled},
};
use crate::{clear_after, search_field::search_field, shortcut::shortcut, view_callback};

/// How long the highlight and the list's own scroll take to follow, with a frame to spare.
const SLIDE: Duration = Duration::from_millis(170);
const FOLLOW: Duration = Duration::from_millis(150);
/// How many rows of room are under the last one, to scroll it clear of the edge.
const ROWS_UNDER: usize = 2;

/// A slide of the highlight, which starts where it was on screen. That file's own row won't do:
/// its folder may have closed, and the rows under it moved up.
struct Slide {
    from: NavPlace,
    /// How far the list was scrolled then, until a frame shows how far that has moved it.
    scrolled: Option<Pixels>,
    _done: Task<()>,
}

pub(super) struct FilesList {
    entries: Vec<Entry>,
    toggled: Toggled,
    scroll: SmoothScroll,
    /// Where the list was painted last.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the highlight was drawn last, or is sliding to.
    at: Option<NavPlace>,
    slide: Option<Slide>,
    /// Counts the highlight's moves, so each one's slide starts over.
    moves: usize,
    /// Whether to bring the file being read into view.
    follow: bool,
    /// The entries or matches it showed in the last frame.
    rows: Vec<usize>,
    /// Which of the files a search found is picked.
    picked: usize,
}

impl FilesList {
    pub fn new(paths: &[PathBuf]) -> Self {
        Self {
            entries: outline::entries(paths),
            toggled: Toggled::new(),
            scroll: SmoothScroll::new(),
            bounds: Rc::default(),
            at: None,
            slide: None,
            moves: 0,
            follow: true,
            rows: Vec::new(),
            picked: 0,
        }
    }

    /// Lists the files at `paths` instead, with the folders that were opened or closed left so.
    pub fn set_files(&mut self, paths: &[PathBuf]) {
        self.entries = outline::entries(paths);
        self.slide = None;
    }

    /// Slides the highlight on from file `from`, which was being read, to the one that now is.
    pub fn slide(&mut self, from: usize, to: usize, cx: &mut Context<ReadingView>) {
        if from == to {
            return;
        }
        outline::moved(&self.entries, from, to, &mut self.toggled);
        self.moves += 1;
        self.follow = true;
        self.slide = self.at.map(|from| Slide {
            from,
            scrolled: Some(self.scrolled()),
            _done: clear_after(SLIDE, |view: &mut ReadingView| view.list.slide = None, cx),
        });
    }

    /// Starts over at the first match, as when what's searched for changed.
    pub fn find_again(&mut self) {
        self.picked = 0;
        self.slide = None;
        self.follow = true;
        self.scroll.jump_to(Pixels::ZERO);
    }

    /// How far the list is scrolled down.
    fn scrolled(&self) -> Pixels {
        (-self.scroll.handle().offset().y).max(Pixels::ZERO)
    }

    /// The row standing for `file` among the `shown` entries: its own, or that of the closed
    /// folder it's in.
    fn place_of(&self, file: usize, shown: &[usize]) -> Option<NavPlace> {
        let row = shown
            .iter()
            .rposition(|&entry| self.entries[entry].files().contains(&file))?;
        let depth = self.entries[shown[row]].depth();
        let row = row as f32;
        Some(NavPlace { row, depth })
    }
}

impl ReadingView {
    fn open_file(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_finding(cx) {
            self.stop_finding(cx);
        }
        self.go_to_file(file, window, cx);
    }

    /// Opens or closes a folder.
    fn toggle_folder(&mut self, folder: &Folder, cx: &mut Context<Self>) {
        let open = self.is_open(folder);
        self.list.toggled.insert(folder.path.clone(), !open);
        self.list.slide = None;
        cx.notify();
    }

    fn is_open(&self, folder: &Folder) -> bool {
        let reading = self.current_file();
        outline::is_open(folder, reading, &self.list.toggled)
    }

    /// How many of `files` are read, which one something blocks isn't.
    pub(super) fn read_in(&self, files: Range<usize>) -> usize {
        files
            .filter(|&file| {
                let file = &self.files[file];
                let blocked = file.body.no_lines().is_some_and(NoLines::blocks);
                !blocked && file.progress.is_done()
            })
            .count()
    }

    pub(super) fn files_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let finding = self.is_finding(cx);
        let (summary, list) = if finding {
            let matches = self.matches(cx);
            let summary = match matches.len() {
                0 => "No file matches".to_string(),
                1 => "1 match".to_string(),
                count => format!("{count} matches"),
            };
            (summary, self.match_list(&matches, window, cx))
        } else {
            let files = self.files.len();
            let summary = format!("{} of {files} files read", self.read_in(0..files));
            (summary, self.tree_list(window, cx))
        };
        let colors = &cx.theme().colors;
        let density = cx.density();
        let field = div()
            .key_context(FINDING)
            .on_action(cx.listener(|this, _: &PreviousMatch, _, cx| this.pick(-1, cx)))
            .on_action(cx.listener(|this, _: &NextMatch, _, cx| this.pick(1, cx)))
            .on_action(cx.listener(Self::open_match))
            .child(
                search_field(&self.find, shortcut(&FindFile, cx), window, cx)
                    .mx_2p5()
                    .mt_2p5(),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(field)
            .child(
                div()
                    .flex_none()
                    .px(density.row_padding)
                    .pt_2p5()
                    .pb_2()
                    .typeset(density.small)
                    .text_color(colors.text_muted)
                    .child(summary),
            )
            .child(list)
            .into_any_element()
    }

    /// The rows on screen of the list's `rows`, after bringing row `current` into view if
    /// it's to be followed.
    fn rows_on_screen(
        &mut self,
        rows: &[usize],
        current: Option<f32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Range<usize> {
        let Some(bounds) = self.list.bounds.get() else {
            return 0..0;
        };
        let height = cx.density().row_height.to_pixels(window.rem_size());
        let page = bounds.size.height;
        let same_rows = self.list.rows == rows;
        if !same_rows {
            self.list.rows = rows.to_vec();
        }
        let rows = rows.len();
        if let Some(row) = current
            && std::mem::take(&mut self.list.follow)
        {
            let row = height * row;
            let from_top = row - self.list.scrolled();
            // Near an edge or past it.
            if from_top < height * 2. || from_top > page - height * 3. {
                let most = height * (rows + ROWS_UNDER) as f32 - page;
                let to = (page * 0.35 - row).max(-most).min(Pixels::ZERO);
                let scroll = &self.list.scroll;
                if same_rows && !cx.reduce_motion() {
                    scroll.glide_to(to, FOLLOW, window, cx);
                } else {
                    // The scroll only knows how long the list was before a folder opened or
                    // closed, so a glide or a jump of its own would stop short.
                    scroll.stop();
                    scroll.handle().set_offset(gpui::point(Pixels::ZERO, to));
                }
            }
        }
        let top = self.list.scrolled();
        let last = ((top + page) / height).ceil() as usize;
        ((top / height) as usize).min(rows)..last.min(rows)
    }

    /// A list `rows` long that draws the `shown` ones, which `drawn` are, between what's `under`
    /// and `on` them. Those two place themselves by the top of the list.
    fn list(
        &self,
        rows: usize,
        shown: Range<usize>,
        drawn: Vec<AnyElement>,
        [under, on]: [Option<AnyElement>; 2],
        cx: &mut Context<Self>,
    ) -> Div {
        let height = cx.density().row_height;
        let placed = shown.zip(drawn).map(|(index, row)| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(height * index as f32)
                .child(row)
        });
        let content = div()
            .relative()
            .flex_none()
            .w_full()
            .h(height * (rows + ROWS_UNDER) as f32)
            .children(under)
            .children(placed)
            .children(on);
        div()
            .debug_selector(|| "reading-files".into())
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                self.list
                    .scroll
                    .scrolls(div().id("files"), cx)
                    .size_full()
                    .child(content),
            )
            .child(noted_bounds(&self.list.bounds))
    }

    fn tree_list(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let entries = outline::shown(&self.list.entries, |folder| self.is_open(folder));
        let place = self.list.place_of(self.current_file(), &entries);
        let rows = entries.len();
        let shown = self.rows_on_screen(&entries, place.map(|place| place.row), window, cx);
        let height = cx.density().row_height.to_pixels(window.rem_size());
        let scrolled = self.list.scrolled();
        self.list.at = place;
        let from = self.list.slide.as_mut().map(|slide| {
            if let Some(before) = slide.scrolled.take() {
                slide.from.row += (scrolled - before) / height;
            }
            (slide.from, self.list.moves)
        });
        let drawn = entries[shown.clone()]
            .iter()
            .map(|&entry| self.entry_row(entry, cx).into_any_element())
            .collect();
        let fill = place.map(|at| FileNavHighlight::fill(at).from(from).into_any_element());
        let guide = place.map(|at| FileNavHighlight::guide(at).from(from).into_any_element());
        // The outermost folder that the rows at the top are in stays over them.
        let over = entries[..(shown.start + 1).min(rows)]
            .iter()
            .rposition(|&entry| self.list.entries[entry].depth() == 0)
            .filter(|&row| scrolled > height * row as f32)
            .map(|row| {
                let filled = place.is_some_and(|place| place.row == row as f32);
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bg(cx.theme().colors.surface_panel)
                    .occlude()
                    .child(self.entry_row(entries[row], cx).filled(filled))
            });
        self.list(rows, shown, drawn, [fill, guide], cx)
            .children(over)
            .into_any_element()
    }

    fn entry_row(&self, entry: usize, cx: &mut Context<Self>) -> FileNavRow {
        let reading = self.current_file();
        match &self.list.entries[entry] {
            Entry::File { index, depth } => self.file_row(*index, cx).depth(*depth),
            Entry::Folder(folder) => {
                let open = self.is_open(folder);
                let files = folder.files.clone();
                let comments = files.clone().map(|file| self.comments.waiting_on(file));
                let toggled = folder.clone();
                FileNavRow::folder(
                    ElementId::Name(format!("folder-{}", folder.path.display()).into()),
                    folder.name.clone(),
                    open,
                    self.read_in(files.clone()),
                    files.len(),
                )
                .depth(folder.depth)
                .comments(if open { 0 } else { comments.sum() })
                .current(files.contains(&reading))
                .on_click(view_callback(cx, move |this: &mut Self, _, cx| {
                    this.toggle_folder(&toggled, cx)
                }))
            }
        }
    }

    fn file_row(&self, index: usize, cx: &mut Context<Self>) -> FileNavRow {
        let file = &self.files[index].file;
        let change = &file.change;
        FileNavRow::file(("file", index), change.name())
            .lines(change.added, change.removed)
            .when_some(self.files[index].body.no_lines(), |row, why| {
                row.note(why.word())
            })
            .deleted(change.status() == FileStatus::Deleted)
            .read(self.files[index].progress.is_done())
            .comments(self.comments.waiting_on(index))
            .current(index == self.current_file())
            .on_click(view_callback(cx, move |this: &mut Self, window, cx| {
                this.open_file(index, window, cx)
            }))
    }
}
