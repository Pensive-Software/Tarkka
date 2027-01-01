//! The list of changed files beside the page, whose highlight follows the file being read.

mod find;

use std::{cell::Cell, ops::Range, path::PathBuf, rc::Rc, time::Duration};

use components::{
    DiffStat, Icon, IconName, ListRow, ListRowHighlight, RowPlace, SmoothScroll, Spinner,
};
use gpui::{AnyElement, App, Bounds, Context, Div, ElementId, Pixels, Window, div, prelude::*};
use model::FileStatus;
use settings::Scope;
use theme::{ActiveTheme, IconSize, Typeset, dp};

use super::{
    FINDING, FindFile, NextMatch, PreviousMatch, ReadingView, checks::failed_mark, file_id,
    loading::Loading, noted_bounds, subject::Subject,
};
use crate::{
    changed_files::{Entry, FileLayout, Folder, Toggled, count, folder_row, outline},
    file_icon::file_icon,
    search_field::search_field,
    shortcut::shortcut,
    slide::Slide,
    view_callback_with,
};

/// How long the highlight and the list's own scroll take to follow, with a frame to spare.
const SLIDE: Duration = Duration::from_millis(170);
const FOLLOW: Duration = Duration::from_millis(150);
/// How many rows of room are under the last one, to scroll it clear of the edge.
const ROWS_UNDER: usize = 2;

/// Where a slide of the highlight starts, which is where it was on screen. That file's own row
/// won't do: its folder may have closed, and the rows under it moved up.
#[derive(Clone, Copy)]
struct Start {
    place: RowPlace,
    /// How far the list was scrolled then, until a frame shows how far that has moved it.
    scrolled: Option<Pixels>,
}

pub(super) struct FilesList {
    paths: Vec<PathBuf>,
    layout: FileLayout,
    entries: Vec<Entry>,
    toggled: Toggled,
    scroll: SmoothScroll,
    /// Whether it's over the page, where the page has no room beside it.
    pub open: bool,
    /// Where the list and the page were painted last.
    pub room: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the list was painted last.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// Where the highlight was drawn last, or is sliding to.
    at: Option<RowPlace>,
    sliding: Slide<Start>,
    /// Brings the file being read into view.
    follow: bool,
    /// The rows it had in the last frame.
    rows: Vec<Entry>,
    /// Counts among the files a search found.
    picked: usize,
}

impl FilesList {
    pub fn new(paths: Vec<PathBuf>, layout: FileLayout) -> Self {
        Self {
            entries: outline::entries(layout, paths.iter().map(PathBuf::as_path)),
            paths,
            layout,
            toggled: Toggled::new(),
            scroll: SmoothScroll::new(),
            open: false,
            room: Rc::default(),
            bounds: Rc::default(),
            at: None,
            sliding: Slide::default(),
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
        self.sliding.stop();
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

    /// `from` is the file that was being read, and `to` the one that now is. Either is `None` for
    /// the overview, whose row isn't in the list, so nothing slides to it or from it.
    pub fn slide(&mut self, from: Option<usize>, to: Option<usize>, cx: &mut Context<ReadingView>) {
        if from == to {
            return;
        }
        outline::moved(&self.entries, from, to, &mut self.toggled);
        self.follow = true;
        self.sliding.stop();
        if let Some(place) = self.at.filter(|_| to.is_some()) {
            let scrolled = Some(self.scrolled());
            let start = Start { place, scrolled };
            (self.sliding).start(start, SLIDE, |view| &mut view.list.sliding, cx);
        }
    }

    /// Goes back to the first match, as when what's searched for changed.
    pub fn find_again(&mut self) {
        self.picked = 0;
        self.sliding.stop();
        self.follow = true;
        self.scroll.jump_to(Pixels::ZERO);
    }

    fn scrolled(&self) -> Pixels {
        (-self.scroll.handle().offset().y).max(Pixels::ZERO)
    }
}

/// How the files of `subject` are listed. A pull request's are a tree until a layout is picked.
pub(super) fn layout(subject: &Subject, cx: &App) -> FileLayout {
    match subject {
        Subject::PullRequest { .. } => {
            FileLayout::picked_in(Scope::Everywhere, cx).unwrap_or(FileLayout::Tree)
        }
        _ => FileLayout::shown_in(Scope::Everywhere, cx),
    }
}

impl ReadingView {
    fn open_file(&mut self, file: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_list(window, cx);
        self.go_to_file(file, window, cx);
    }

    fn toggle_folder(&mut self, folder: &Folder, cx: &mut Context<Self>) {
        self.list.toggled.insert(folder.path.clone(), !folder.open);
        self.list.sliding.stop();
        cx.notify();
    }

    pub(super) fn files_panel(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let stack = self.stack_list(window, cx);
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
            let count = match (&self.loading, self.overview()) {
                (Loading::Done { .. }, _) | (_, None) => self.files.len(),
                (_, Some(overview)) => overview.known.pull().files,
            };
            let summary = match count {
                1 => "1 file".to_string(),
                count => format!("{count} files"),
            };
            let list = match (&self.loading, self.instead_of_files(cx)) {
                // The spinner beside the count says so, or the overview says why not.
                (Loading::Slow, _) => div().into_any_element(),
                _ if self.is_opening() => div().into_any_element(),
                (_, Some(instead)) => instead.into_any_element(),
                (_, None) => self.tree_list(window, cx),
            };
            (summary, list)
        };
        let slow = self.loading == Loading::Slow && !finding;
        let overview = self
            .is_pull_request()
            .then(|| self.overview_row(finding, cx));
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
            .children(stack)
            .child(field)
            .children(overview)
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
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .children(slow.then(|| Spinner::new("files").size(IconSize::Small)))
                            .child(summary),
                    )
                    // What a search finds is always flat.
                    .children(
                        (!finding && !self.files.is_empty())
                            .then(|| layout(&self.subject, cx).switch(Scope::Everywhere)),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    /// Goes to the top of the page. What a search found is what's selected while there is one.
    fn overview_row(&self, finding: bool, cx: &mut Context<Self>) -> Div {
        let selected = self.reads_overview() && !finding;
        let icon = Icon::new(IconName::BookOpen).color(match selected {
            true => cx.theme().colors.text_strong,
            false => cx.theme().colors.text_muted,
        });
        // Seen from the code too, where the checks and the conversation aren't.
        let ends_with = self.overview().map(|overview| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .children(overview.failed().then(|| failed_mark(cx)))
                .children(comment_count(overview.conversation.said, cx))
        });
        let row = ListRow::new("overview", "Overview")
            .leading(icon)
            .when_some(ends_with, ListRow::trailing)
            .selected(selected)
            .on_click(view_callback_with(
                cx,
                |this: &mut Self, _: usize, window, cx| {
                    this.close_list(window, cx);
                    this.go_to_overview(window, cx);
                },
            ));
        div().flex_none().px_2().pt_2().child(row)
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
        self.list.show_as(layout(&self.subject, cx));
        let reading = self.current_file();
        let rows = outline::shown(&self.list.entries, reading, &self.list.toggled);
        let at = reading.and_then(|reading| rows.iter().position(|row| row.stands_for(reading)));
        let place = at.map(|at| RowPlace {
            row: at as f32,
            depth: rows[at].depth(),
        });
        let shown = self.rows_on_screen(&rows, place.map(|place| place.row), window, cx);
        let height = cx.density().row_height.to_pixels(window.rem_size());
        let scrolled = self.list.scrolled();
        self.list.at = place;
        let from = self.list.sliding.start_mut().map(|start| {
            if let Some(before) = start.scrolled.take() {
                start.place.row += (scrolled - before) / height;
            }
            start.place
        });
        let from = from.zip(self.list.sliding.nth());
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
                    .block_mouse_except_scroll()
                    .child(self.list_row(&rows[row], reading, cx))
            });
        self.list(rows.len(), shown, drawn, [fill, guide], cx)
            .children(over)
            .into_any_element()
    }

    /// The row of file `reading`, or of the closed folder it's in, is the selected one.
    fn list_row(&self, row: &Entry, reading: Option<usize>, cx: &mut Context<Self>) -> ListRow {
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
        .selected(reading.is_some_and(|reading| row.stands_for(reading)))
    }

    fn file_row(&self, index: usize, cx: &mut Context<Self>) -> ListRow {
        let layout = self.layout;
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
        ListRow::new(file_id(&change.path), change.name())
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
                move |this: &mut Self, _: usize, window, cx| {
                    if this.layout == layout {
                        this.open_file(index, window, cx)
                    }
                },
            ))
    }
}

/// How many `comments` wait on what a row is for, if any do, before what else it ends with.
fn after_comments(comments: usize, ends_with: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .children(comment_count(comments, cx))
        .child(ends_with)
}

/// `None` for no comments.
fn comment_count(comments: usize, cx: &App) -> Option<Div> {
    let icon = Icon::new(IconName::MessageSquare)
        .size(IconSize::Small)
        .color(cx.theme().colors.text_muted);
    let count = (comments > 0).then(|| count(comments, |colors| colors.text, cx))?;
    let comments = div().flex().items_center().gap_1();
    Some(comments.child(icon).child(count))
}

#[cfg(test)]
mod tests;
