//! The list of changed files beside the page, whose highlight follows the file being read.

mod find;

use std::{cell::Cell, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use components::{DiffStat, Icon, IconName, ListRow, ListRowHighlight, RowPlace, SmoothScroll};
use gpui::{
    AnyElement, App, Bounds, Context, Div, ElementId, Pixels, Task, Window, div, prelude::*,
};
use model::FileStatus;
use settings::Scope;
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{FINDING, FindFile, NextMatch, PreviousMatch, ReadingView, noted_bounds};
use crate::{
    changed_files::{Entry, FileLayout, Folder, Toggled, count, folder_row, outline},
    clear_after,
    file_icon::file_icon,
    search_field::search_field,
    shortcut::shortcut,
    view_callback_with,
};

/// How long the highlight and the list's own scroll take to follow, with a frame to spare.
const SLIDE: Duration = Duration::from_millis(170);
const FOLLOW: Duration = Duration::from_millis(150);
/// How many rows of room are under the last one, to scroll it clear of the edge.
const ROWS_UNDER: usize = 2;

/// A slide of the highlight, which starts where it was on screen. That file's own row won't do:
/// its folder may have closed, and the rows under it moved up.
struct Slide {
    from: RowPlace,
    /// How far the list was scrolled then, until a frame shows how far that has moved it.
    scrolled: Option<Pixels>,
    _done: Task<()>,
}

pub(super) struct FilesList {
    paths: Vec<PathBuf>,
    layout: FileLayout,
    entries: Vec<Entry>,
    toggled: Toggled,
    scroll: SmoothScroll,
    /// Where the list was painted last.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the highlight was drawn last, or is sliding to.
    at: Option<RowPlace>,
    slide: Option<Slide>,
    /// Counts the highlight's moves, so each one's slide starts over.
    moves: usize,
    /// Brings the file being read into view.
    follow: bool,
    /// The rows it had in the last frame.
    rows: Vec<Entry>,
    /// Counts among the files a search found.
    picked: usize,
}

impl FilesList {
    pub fn new(paths: Vec<PathBuf>, cx: &App) -> Self {
        let layout = FileLayout::shown_in(Scope::Everywhere, cx);
        Self {
            entries: outline::entries(layout, paths.iter().map(PathBuf::as_path)),
            paths,
            layout,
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

    /// Keeps the folders that were opened or closed as they are.
    pub fn set_files(&mut self, paths: Vec<PathBuf>) {
        self.paths = paths;
        self.list_again();
    }

    fn list_again(&mut self) {
        self.entries = outline::entries(self.layout, self.paths.iter().map(PathBuf::as_path));
        self.slide = None;
    }

    fn show_as(&mut self, layout: FileLayout) {
        if layout == self.layout {
            return;
        }
        self.layout = layout;
        self.toggled.clear();
        self.rows.clear();
        self.follow = true;
        self.list_again();
    }

    /// `from` is the file that was being read, and `to` the one that now is.
    pub fn slide(&mut self, from: usize, to: usize, cx: &mut Context<ReadingView>) {
        if from == to {
            return;
        }
        outline::moved(&self.entries, Some(from), Some(to), &mut self.toggled);
        self.moves += 1;
        self.follow = true;
        self.slide = self.at.map(|from| Slide {
            from,
            scrolled: Some(self.scrolled()),
            _done: clear_after(SLIDE, |view: &mut ReadingView| view.list.slide = None, cx),
        });
    }

    /// Goes back to the first match, as when what's searched for changed.
    pub fn find_again(&mut self) {
        self.picked = 0;
        self.slide = None;
        self.follow = true;
        self.scroll.jump_to(Pixels::ZERO);
    }

    fn scrolled(&self) -> Pixels {
        (-self.scroll.handle().offset().y).max(Pixels::ZERO)
    }
}

impl ReadingView {
    fn open_file(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_finding(cx) {
            self.stop_finding(cx);
        }
        self.go_to_file(file, window, cx);
    }

    fn toggle_folder(&mut self, folder: &Folder, cx: &mut Context<Self>) {
        self.list.toggled.insert(folder.path.clone(), !folder.open);
        self.list.slide = None;
        cx.notify();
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
            let summary = match self.files.len() {
                1 => "1 file".to_string(),
                count => format!("{count} files"),
            };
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
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(density.row_height + dp(8.))
                    .mt_1()
                    .pl_4()
                    .pr_2p5()
                    .typeset(density.small)
                    .text_color(colors.text_muted)
                    .child(summary)
                    // What a search finds is always flat.
                    .children((!finding).then(|| FileLayout::switch(Scope::Everywhere, cx))),
            )
            .child(list)
            .into_any_element()
    }

    /// Brings row `current` into view first, if it's to be followed.
    fn rows_on_screen(
        &mut self,
        rows: &[Entry],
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

    /// `rows` is how long the whole list is, and `drawn` the rows in `shown`. What's `under` and
    /// `on` them is placed by the top of the list.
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
                    .px_2()
                    .child(content),
            )
            .child(noted_bounds(&self.list.bounds))
    }

    fn tree_list(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        self.list
            .show_as(FileLayout::shown_in(Scope::Everywhere, cx));
        let reading = self.current_file();
        let rows = outline::shown(&self.list.entries, Some(reading), &self.list.toggled);
        let at = rows.iter().position(|row| row.stands_for(reading));
        let place = at.map(|at| RowPlace {
            row: at as f32,
            depth: rows[at].depth(),
        });
        let shown = self.rows_on_screen(&rows, place.map(|place| place.row), window, cx);
        let height = cx.density().row_height.to_pixels(window.rem_size());
        let scrolled = self.list.scrolled();
        self.list.at = place;
        let from = self.list.slide.as_mut().map(|slide| {
            if let Some(before) = slide.scrolled.take() {
                slide.from.row += (scrolled - before) / height;
            }
            (slide.from, self.list.moves)
        });
        let drawn = rows[shown.clone()]
            .iter()
            .map(|row| {
                self.list_row(row, reading, cx)
                    .without_fill()
                    .into_any_element()
            })
            .collect();
        let fill = place.map(|at| ListRowHighlight::fill(at).from(from).into_any_element());
        let guide = place.map(|at| ListRowHighlight::guide(at).from(from).into_any_element());
        // The outermost folder that the rows at the top are in stays over them.
        let over = rows[..(shown.start + 1).min(rows.len())]
            .iter()
            .rposition(|row| matches!(row, Entry::Folder(folder) if folder.depth == 0))
            .filter(|&row| scrolled > height * row as f32)
            .map(|row| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .px_2()
                    .bg(cx.theme().colors.surface_panel)
                    .occlude()
                    .child(self.list_row(&rows[row], reading, cx))
            });
        self.list(rows.len(), shown, drawn, [fill, guide], cx)
            .children(over)
            .into_any_element()
    }

    /// The row of file `reading`, or of the closed folder it's in, is the selected one.
    fn list_row(&self, row: &Entry, reading: usize, cx: &mut Context<Self>) -> ListRow {
        match row {
            Entry::File {
                index,
                depth,
                place,
            } => self
                .file_row(*index, cx)
                .depth(*depth)
                .when_some(place.clone(), ListRow::detail),
            Entry::Folder(folder) => {
                let id = format!("folder-{}", folder.path.display());
                let toggled = folder.clone();
                folder_row(ElementId::Name(id.into()), folder)
                    .when(!folder.open, |row| {
                        let files = folder.files.clone();
                        let comments = files.map(|file| self.comments.waiting_on(file)).sum();
                        let files = count(folder.files.len(), |colors| colors.text_muted, cx);
                        row.trailing(after_comments(comments, files, cx))
                    })
                    .on_click(view_callback_with(
                        cx,
                        move |this: &mut Self, _: usize, _, cx| this.toggle_folder(&toggled, cx),
                    ))
            }
        }
        .selected(row.stands_for(reading))
    }

    fn file_row(&self, index: usize, cx: &mut Context<Self>) -> ListRow {
        let file = &self.files[index];
        let change = &file.file.change;
        let ends_with = match file.body.no_lines() {
            Some(why) => div()
                .typeset(cx.density().small)
                .text_color(cx.theme().colors.text_muted)
                .child(why.word())
                .into_any_element(),
            None => DiffStat::new(change.added, change.removed).into_any_element(),
        };
        ListRow::new(("file", index), change.name())
            .narrow()
            .leading(file_icon(&change.path, &self.projects, cx))
            .crossed_out(change.status() == FileStatus::Deleted)
            .trailing(after_comments(
                self.comments.waiting_on(index),
                ends_with,
                cx,
            ))
            .on_click(view_callback_with(
                cx,
                move |this: &mut Self, _: usize, window, cx| this.open_file(index, window, cx),
            ))
    }
}

/// How many `comments` wait on what a row is for, if any do, before what else it ends with.
fn after_comments(comments: usize, ends_with: impl IntoElement, cx: &App) -> Div {
    let icon = Icon::new(IconName::MessageSquare)
        .size(IconSize::Small)
        .color(cx.theme().colors.text_muted);
    let comments = (comments > 0).then(|| {
        div().flex().items_center().gap_1().child(icon).child(count(
            comments,
            |colors| colors.text,
            cx,
        ))
    });
    div()
        .flex()
        .items_center()
        .gap_2()
        .children(comments)
        .child(ends_with)
}

#[cfg(test)]
mod tests;
