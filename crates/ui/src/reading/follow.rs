//! Follows the files as they change, come, go and are renamed, and leaves the rest of the page as
//! it was: where the reader is, what they've read and what they've written.

use std::collections::{HashMap, HashSet};

use gpui::{App, Context, Entity, Pixels};
use model::{DiffLine, Document};

use super::{
    ReadFile, ReadingView,
    comments::Code,
    dropped::What,
    outline,
    page_file::PageFile,
    picking::{Pick, PickedBy},
    snippet::{diff_text, snippet},
    texts::Moves,
};

/// Where each file that was on the page went.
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

    /// Where `file`'s lines went, by its place now, if they changed.
    pub fn moves(&self, file: usize) -> Option<&Moves> {
        self.moves.get(&file)
    }

    /// `pick` on the lines that now show closest to its own, unless its file has none.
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
}

/// A row by what it shows, to find it among others.
struct Spot {
    file: usize,
    /// How far under its file's header it is.
    under: usize,
    line: Option<DiffLine>,
}

impl ReadingView {
    /// Takes `files` in place of the ones on the page. One with the path of a file that's there, or
    /// that Git says was renamed from it, is that file.
    pub fn set_files(&mut self, mut files: Vec<ReadFile>, cx: &mut Context<Self>) {
        if !self.listed_beside {
            outline::sort(&mut files, |file| &file.change.path);
        }
        self.follow(files, cx);
        cx.notify();
    }

    /// Puts `read` in the place of the file with its path, as when that one was read again.
    pub fn replace_file(&mut self, read: ReadFile, cx: &mut Context<Self>) {
        let mut files = self.read_files();
        let mut same = files.iter_mut();
        if let Some(file) = same.find(|file| file.change.path == read.change.path) {
            *file = read;
            self.follow(files, cx);
            cx.notify();
        }
    }

    /// Has the next frame follow the documents, all at once however many change before it.
    pub(super) fn document_changed(&mut self, _: Entity<Document>, cx: &mut Context<Self>) {
        self.following = true;
        cx.notify();
    }

    /// Follows the documents that changed since the page was laid out.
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

        self.keep_draft(draft, &followed, cx);
        self.follow_comments(&followed, cx);
        self.pick = (self.pick).and_then(|pick| followed.pick(pick, &self.files, cx));
        self.hovered_title = self.hovered_title.and_then(|file| followed.place(file));
        if !same_paths {
            let paths: Vec<_> = (self.files.iter())
                .map(|file| file.file.change.path.clone())
                .collect();
            self.list.set_files(&paths);
        }

        self.lay_out();

        self.judge_comments(&followed, cx);
        let row = |top: Option<(Spot, Pixels)>| {
            let (spot, past) = top?;
            let stays = followed.place(spot.file).is_some();
            Some((
                self.row_of_spot(&spot, &followed, cx)?,
                if stays { past } else { Pixels::ZERO },
            ))
        };
        let current_changed = current.as_ref().is_some_and(|spot| {
            let file = followed.place(spot.file);
            file.is_none_or(|file| followed.moves(file).is_some())
        });
        let current = self.change_of_spot(current, &followed, cx);
        let held = row(top);
        let home =
            home.map(|(current, top)| (self.change_of_spot(current, &followed, cx), row(top)));
        self.held = held;
        self.current = current;
        if let (Some(home), Some((current, top))) = (&mut self.comment_list.home, home) {
            home.current = current;
            home.top = top;
            home.pick = home
                .pick
                .and_then(|pick| followed.pick(pick, &self.files, cx));
        }
        if current_changed && self.picked_by == PickedBy::Page && self.writing.is_none() {
            self.pick_change(self.current);
        }
        // The new lines on screen wait their turn to count as read.
        self.reading = None;
    }

    /// Puts `files` on the page, each keeping what's known of the one it was.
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

    /// The row at the top of the page, and how far past it the page is.
    pub(super) fn top(&self) -> Option<(usize, Pixels)> {
        let measured = self.measured.is_some() && self.geometry.rows() > 0;
        self.held.or_else(|| {
            let row = measured.then(|| self.geometry.row_at(self.scroll_top()))?;
            Some((row, self.scroll_top() - self.geometry.top(row)))
        })
    }

    fn spot(&self, row: usize) -> Option<Spot> {
        let shown = self.lines.rows.get(row)?;
        Some(Spot {
            file: shown.file,
            under: row - self.lines.header(shown.file),
            line: shown.line(),
        })
    }

    /// The row that shows what's closest to `spot` now, or the next file still there once its own
    /// is gone.
    fn row_of_spot(&self, spot: &Spot, followed: &Followed, cx: &App) -> Option<usize> {
        let Some(file) = followed.place(spot.file) else {
            let next = followed.places[spot.file..].iter().flatten().next();
            let last = self.files.len().checked_sub(1)?;
            return Some(self.lines.header(next.map_or(last, |&next| next)));
        };
        let moved = followed
            .moves(file)
            .zip(spot.line)
            .and_then(|(moves, line)| {
                let line = moves.follow(line).unwrap_or_else(|replaced| replaced);
                self.lines.row_of(file, self.files[file].nearest(line, cx)?)
            });
        let rows = self.lines.rows_of(file);
        Some(moved.unwrap_or_else(|| (rows.start + spot.under).min(rows.end - 1)))
    }

    /// The change `spot` is in or just before.
    fn change_of_spot(&self, spot: Option<Spot>, followed: &Followed, cx: &App) -> usize {
        let Some(row) = spot.and_then(|spot| self.row_of_spot(&spot, followed, cx)) else {
            return 0;
        };
        let changes = self.lines.changes_in(self.lines.rows[row].file);
        let before =
            self.lines.changes[changes.clone()].partition_point(|change| change.rows.end <= row);
        (changes.start + before).min(changes.end.saturating_sub(1))
    }

    /// The code from the first to the last of `lines`, as the page shows it.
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

    /// Has every comment go where its file and its lines went.
    fn follow_comments(&mut self, followed: &Followed, cx: &App) {
        let dropped = self.dropped.comments_mut();
        let comments = self.comments.iter_mut().chain(dropped);
        let comments = comments.chain(self.writing.as_mut().and_then(|it| it.was_mut()));
        for comment in comments {
            comment.follow(followed, &mut self.files, cx);
        }
        self.dropped.keep(|what| match what {
            What::Comment(_) => true,
            What::Draft { pick, .. } => match followed.pick(*pick, &self.files, cx) {
                Some(now) => {
                    *pick = now;
                    true
                }
                None => false,
            },
        });
        for &file in followed.moves.keys() {
            self.comments.color_again(file);
        }
    }

    /// Takes the comments you haven't sent off lines that no longer show, now that the page is laid
    /// out, and notes the code the others are on.
    fn judge_comments(&mut self, followed: &Followed, cx: &App) {
        let placed: Vec<_> = (self.comments.unsent())
            .filter_map(|comment| Some((comment.id, comment.file?, comment.lines()?)))
            .filter(|(_, file, _)| followed.moves(*file).is_some())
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
}

#[cfg(test)]
mod tests;
