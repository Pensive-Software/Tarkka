//! Follows the files as they change, come, go and are renamed, and leaves the rest of the page as
//! it was: where the reader is and what they've written.

use std::collections::{HashMap, HashSet};

use gpui::{App, Context, Entity, Pixels};
use model::{DiffLine, Document, list_order};

use super::{
    ReadFile, ReadingView,
    comments::{Code, CommentId},
    dropped::What,
    page_file::PageFile,
    picking::{Pick, PickedBy},
    snippet::{diff_text, snippet},
    texts::Moves,
    writing::Target,
};

/// Where each file that was on the page went, and its lines.
pub(super) struct Followed {
    /// Its place now, by the one it had, or `None` once it's gone.
    places: Vec<Option<usize>>,
    /// Where the lines went of each file that changed, by its place now.
    moves: HashMap<usize, Moves>,
}

impl Followed {
    pub fn place(&self, file: usize) -> Option<usize> {
        self.places[file]
    }

    /// `file` is its place now. `None` when its lines didn't change.
    pub fn moves(&self, file: usize) -> Option<&Moves> {
        self.moves.get(&file)
    }

    /// Moves `pick` to the lines that now show closest to its own. `None` when its file has none.
    pub fn pick(&self, pick: Pick, files: &[PageFile], cx: &App) -> Option<Pick> {
        let file = self.place(pick.file)?;
        let near = |line| match self.moves(file) {
            Some(moves) => {
                files[file].nearest(moves.follow(line).unwrap_or_else(|replaced| replaced), cx)
            }
            None => Some(line),
        };
        Some(Pick {
            file,
            from: near(pick.from)?,
            to: near(pick.to)?,
        })
    }

    /// The same for where a comment is being written.
    pub fn target(&self, target: Target, files: &[PageFile], cx: &App) -> Option<Target> {
        match target {
            Target::Lines(pick) => self.pick(pick, files, cx).map(Target::Lines),
            Target::File(file) => self.place(file).map(Target::File),
        }
    }
}

/// A row by what it shows, to find it among others.
struct Spot {
    file: usize,
    /// The line of code that the row shows, or the closest one above it.
    line: Option<DiffLine>,
    /// How many rows it is below that line, or below its file's header when no line is above it.
    under: usize,
}

impl ReadingView {
    /// Replaces the files on the page. One with the path of a file that's there, or that Git says
    /// was renamed from it, counts as that file.
    pub fn set_files(&mut self, mut files: Vec<ReadFile>, cx: &mut Context<Self>) {
        files.sort_by_cached_key(|file| list_order(&file.change.path));
        self.follow(files, cx);
        cx.notify();
    }

    /// The next frame follows the documents all at once, however many change before it.
    pub(super) fn document_changed(&mut self, _: Entity<Document>, cx: &mut Context<Self>) {
        self.following = true;
        cx.notify();
    }

    /// Does nothing when no document changed since the page was laid out.
    pub(super) fn follow_documents(&mut self, cx: &mut Context<Self>) {
        if self.following {
            self.follow(self.read_files(), cx);
        }
    }

    fn read_files(&self) -> Vec<ReadFile> {
        self.files.iter().map(|file| file.file.clone()).collect()
    }

    fn follow(&mut self, files: Vec<ReadFile>, cx: &mut Context<Self>) {
        self.following = false;
        let same_paths = self.files.len() == files.len()
            && (self.files.iter().zip(&files))
                .all(|(was, now)| was.file.change.path == now.change.path);
        let draft = self.draft(cx);
        let kept = self.kept_draft(cx).filter(|_| self.is_pull_request());
        let followed = self.take_files(files, cx);
        if same_paths && followed.moves.is_empty() {
            return;
        }

        let top = self
            .top()
            .and_then(|(row, past)| Some((self.spot(row)?, past)));
        let change = |change: usize| self.spot(self.lines.changes.get(change)?.rows.start);
        let current = change(self.current);
        let home = self.comment_list.home.as_ref().map(|home| {
            let top = home
                .top
                .and_then(|(row, past)| Some((self.spot(row)?, past)));
            (change(home.current), top)
        });

        self.keep_draft(draft, kept, &followed, cx);
        self.follow_comments(&followed, cx);
        self.pick = (self.pick).and_then(|pick| followed.pick(pick, &self.files, cx));
        self.hovered_title = self.hovered_title.and_then(|file| followed.place(file));
        if !same_paths {
            let paths = (self.files.iter())
                .map(|file| file.file.change.path.clone())
                .collect();
            self.list.set_files(paths);
        }

        self.lay_out();

        self.judge_comments(|file| followed.moves(file).is_some(), cx);
        let row = |top: Option<(Spot, Pixels)>| {
            let (spot, past) = top?;
            let stays = followed.place(spot.file).is_some();
            Some((
                self.row_of_spot(&spot, &followed, cx)?,
                if stays { past } else { Pixels::ZERO },
            ))
        };
        let current_changed = current.as_ref().is_none_or(|spot| {
            let file = followed.place(spot.file);
            file.is_none_or(|file| followed.moves(file).is_some())
        });
        let current = self.change_of_spot(current, &followed, cx);
        let held = row(top);
        let home =
            home.map(|(current, top)| (self.change_of_spot(current, &followed, cx), row(top)));
        self.hold(held);
        self.current = current;
        if let (Some(home), Some((current, top))) = (&mut self.comment_list.home, home) {
            home.current = current;
            home.top = top;
            home.pick = home
                .pick
                .and_then(|pick| followed.pick(pick, &self.files, cx));
        }
        let picks = self.picked_by == PickedBy::Page && self.writing.is_none();
        if current_changed && picks && !self.reads_overview() {
            self.pick_change(self.current);
        }
    }

    /// Each file keeps what's known of the one it was.
    fn take_files(&mut self, files: Vec<ReadFile>, cx: &mut Context<Self>) -> Followed {
        let was = std::mem::take(&mut self.files);
        let mut followed = Followed {
            places: vec![None; was.len()],
            moves: HashMap::new(),
        };
        let mut by_path: HashMap<_, _> = (was.into_iter().enumerate())
            .map(|(place, file)| (file.file.change.path.clone(), (place, file)))
            .collect();
        let paths: HashSet<_> = files.iter().map(|file| file.change.path.clone()).collect();
        for (now, read) in files.into_iter().enumerate() {
            let renamed_from = read.change.renamed_from.as_ref();
            let was = by_path
                .remove(&read.change.path)
                .or_else(|| by_path.remove(renamed_from.filter(|from| !paths.contains(*from))?));
            self.files.push(match was {
                Some((place, mut file)) => {
                    followed.places[place] = Some(now);
                    if let Some(moves) = file.update(read, cx) {
                        followed.moves.insert(now, moves);
                    }
                    file
                }
                None => PageFile::new(read, cx),
            });
        }
        followed
    }

    /// Lays the page out with other comments on it. The row at the top stays there, or the closest
    /// one over it that's still on the page.
    pub(super) fn lay_out_in_place(&mut self) {
        let top = self.top();
        let was = self.lines.rows.clone();
        self.lay_out();
        let rows = &self.lines.rows;
        let now = |(row, past): (usize, Pixels)| {
            let stays = |row: usize| rows.iter().position(|it| *it == was[row]);
            match stays(row) {
                Some(row) => Some((row, past)),
                None => Some(((0..row).rev().find_map(stays)?, Pixels::ZERO)),
            }
        };
        let held = top.and_then(now);
        if let Some(home) = &mut self.comment_list.home {
            home.top = home.top.and_then(now);
        }
        self.hold(held);
    }

    /// Keeps a row in place while the page is laid out again. The second part is how far past the
    /// row the page is.
    pub(super) fn hold(&mut self, top: Option<(usize, Pixels)>) {
        self.held = top.map(|(row, past)| (row, self.scroll_top() - past));
    }

    /// The row at the top, once the page is laid out.
    pub(super) fn top(&self) -> Option<(usize, Pixels)> {
        let measured = self.measured.is_some();
        let held = (self.held).map(|(row, was)| (row, self.scroll_top() - was));
        held.or_else(|| self.row_at_top().filter(|_| measured))
    }

    fn spot(&self, row: usize) -> Option<Spot> {
        let file = self.lines.rows.get(row)?.file;
        let header = self.lines.header(file);
        let line = |row: usize| self.lines.rows[row].line();
        let mut above = (header..=row).rev();
        let above = above.find(|&row| line(row).is_some()).unwrap_or(header);
        Some(Spot {
            file,
            line: line(above),
            under: row - above,
        })
    }

    /// Finds what's closest to `spot` now, or the next file still there once its own is gone.
    fn row_of_spot(&self, spot: &Spot, followed: &Followed, cx: &App) -> Option<usize> {
        let Some(file) = followed.place(spot.file) else {
            let next = followed.places[spot.file..].iter().flatten().next();
            let last = self.files.len().checked_sub(1)?;
            return Some(self.lines.header(next.map_or(last, |&next| next)));
        };
        let line = spot.line.map(|line| match followed.moves(file) {
            Some(moves) => moves.follow(line).unwrap_or_else(|replaced| replaced),
            None => line,
        });
        let above =
            line.and_then(|line| self.lines.row_of(file, self.files[file].nearest(line, cx)?));
        let rows = self.lines.rows_of(file);
        Some((above.unwrap_or(rows.start) + spot.under).min(rows.end - 1))
    }

    /// Counts a change just after `spot` too.
    fn change_of_spot(&self, spot: Option<Spot>, followed: &Followed, cx: &App) -> usize {
        let Some(row) = spot.and_then(|spot| self.row_of_spot(&spot, followed, cx)) else {
            return 0;
        };
        let changes = self.lines.changes_in(self.lines.rows[row].file);
        let before =
            self.lines.changes[changes.clone()].partition_point(|change| change.rows.end <= row);
        (changes.start + before).min(changes.end.saturating_sub(1))
    }

    /// Reads the code as the page shows it.
    pub(super) fn code(&self, file: usize, (from, to): (DiffLine, DiffLine)) -> Option<Code> {
        let rows = self.pick_rows(Pick { file, from, to })?;
        let texts = self.files[file].texts.as_ref()?;
        Some(Code {
            lines: (rows.clone())
                .filter_map(|row| self.lines.rows[row].line())
                .collect(),
            diff: diff_text(&snippet(&self.lines, rows), texts),
        })
    }

    /// Moves dropped comments and the one being written too.
    fn follow_comments(&mut self, followed: &Followed, cx: &App) {
        let dropped = self.dropped.comments_mut();
        let comments = self.comments.iter_mut().chain(dropped);
        let comments = comments.chain(self.writing.as_mut().and_then(|it| it.was_mut()));
        for comment in comments {
            comment.follow(followed, &mut self.files, cx);
        }
        self.dropped.keep(|what| match what {
            What::Deleted(_) | What::Copied(_) | What::Reply { .. } | What::DeletedReply { .. } => {
                true
            }
            What::Draft { target, .. } => match followed.target(*target, &self.files, cx) {
                Some(now) => {
                    *target = now;
                    true
                }
                None => false,
            },
        });
    }

    /// Takes the comments you haven't sent off lines that no longer show, and notes the code the
    /// others are on, as the page is laid out now. Only looks at files that `changed`.
    pub(super) fn judge_comments(&mut self, changed: impl Fn(usize) -> bool, cx: &App) {
        let placed: Vec<_> = (self.comments.unsent())
            .filter_map(|comment| Some((comment.id, comment.file?, comment.lines()?)))
            .filter(|(_, file, _)| changed(*file))
            .collect();
        for (id, file, lines) in placed {
            let code = self.code(file, lines);
            let settled = self.files[file].is_settled(cx);
            let comment = self.comments.get_mut(id).expect("it was just listed");
            match code {
                Some(code) => comment.code = Some(code),
                None if settled => comment.outdate(),
                None => {}
            }
        }
    }

    /// The same for the files that `comments` are on.
    pub(super) fn judge(&mut self, comments: &[CommentId], cx: &App) {
        let files = comments
            .iter()
            .filter_map(|&id| self.comments.get(id)?.file);
        let files: Vec<_> = files.collect();
        self.judge_comments(|file| files.contains(&file), cx);
    }
}

#[cfg(test)]
mod tests;
