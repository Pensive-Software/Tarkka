//! A file with no lines to settle it by, such as a picture, as one conflict over all of it.
//! Accepting a side writes the file as that side has it and settles it, so which side has its
//! answer is read back from what's on disk.

use std::{path::Path, sync::Arc};

use components::{Answer, Preview};
use gpui::{App, AppContext as _, Context, RenderImage, Task};
use model::{BinaryConflict, ConflictSide, Rope, Version, conflicts};

use super::{ConflictScreen, picture::preview, settling::Given};
use crate::editor::other;

pub(super) struct BinaryFile {
    conflict: BinaryConflict,
    ours: Option<Preview>,
    theirs: Option<Preview>,
    on_disk: Option<Preview>,
    holds: Holds,
    /// What was on disk before an answer went over it, when neither side has it: someone's own, or
    /// text Git merged.
    replaced: Option<Version>,
    /// Reads it again after something changed in the worktree.
    pub following: Option<Task<()>>,
}

/// What's on disk.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    /// The file as this side has it, which can be no file at all.
    Side(ConflictSide),
    /// Someone's own.
    Own,
    /// Text with conflict markers in it, which Git wrote for a file Tarkka can't read as text.
    Markers,
    /// Nothing, though neither side deleted it.
    Nothing,
}

impl Holds {
    fn of(conflict: &BinaryConflict) -> Self {
        let marked = |bytes| !conflicts(&Rope::from(String::from_utf8_lossy(bytes))).is_empty();
        match (conflict.taken(), conflict.on_disk.bytes()) {
            (Some(side), _) => Self::Side(side),
            (None, None) => Self::Nothing,
            (None, Some(bytes)) if marked(bytes) => Self::Markers,
            (None, Some(_)) => Self::Own,
        }
    }
}

impl BinaryFile {
    /// Draws what each side has, so it's made off the UI thread.
    pub fn new(conflict: BinaryConflict) -> Self {
        Self {
            ours: preview(&conflict.ours),
            theirs: preview(&conflict.theirs),
            on_disk: preview(&conflict.on_disk),
            holds: Holds::of(&conflict),
            replaced: None,
            following: None,
            conflict,
        }
    }

    pub fn side(&self, side: ConflictSide) -> Option<&Preview> {
        match side {
            ConflictSide::Theirs => self.theirs.as_ref(),
            _ => self.ours.as_ref(),
        }
    }

    /// What the result has: the file once it's `settled`, and before that only someone's own, since
    /// what's there otherwise is as the merge left it.
    pub fn result(&self, settled: bool) -> Option<&Preview> {
        self.on_disk.as_ref().filter(|_| settled || self.is_own())
    }

    /// The answer `side` has once the file is `settled`. Someone's own dismisses both.
    pub fn answer(&self, side: ConflictSide, settled: bool) -> Option<Answer> {
        settled.then(|| match self.holds == Holds::Side(side) {
            true => Answer::Accepted,
            false => Answer::Dismissed,
        })
    }

    pub fn is_own(&self) -> bool {
        self.holds == Holds::Own
    }

    /// Whether what's on disk is in neither side, so an answer over it has to keep it.
    fn is_only_on_disk(&self) -> bool {
        matches!(self.holds, Holds::Own | Holds::Markers)
    }

    pub fn is_missing(&self) -> bool {
        self.holds == Holds::Nothing
    }

    pub fn was_deleted_on(&self, side: ConflictSide) -> bool {
        *self.conflict.side(side) == Version::Missing
    }

    /// Every picture it holds on to.
    fn images(&self) -> impl Iterator<Item = Arc<RenderImage>> {
        let previews = [&self.ours, &self.theirs, &self.on_disk];
        let pictures = (previews.into_iter().flatten()).filter_map(|it| it.picture.as_ref());
        pictures.map(|picture| picture.image.clone())
    }

    /// What goes back on disk when its answer is taken back.
    fn before(&self) -> Version {
        match &self.replaced {
            Some(replaced) => replaced.clone(),
            None if self.is_only_on_disk() => self.conflict.on_disk.clone(),
            None => self.conflict.as_merged().clone(),
        }
    }

    /// Has the file as `side` does.
    fn take(&mut self, side: ConflictSide, cx: &mut App) {
        if self.is_only_on_disk() {
            self.replaced = Some(self.conflict.on_disk.clone());
        }
        let shows = self.side(side).cloned();
        self.put(self.conflict.side(side).clone(), shows, cx);
    }

    /// Has the file as `on_disk`, which `shows` draws.
    fn put(&mut self, on_disk: Version, shows: Option<Preview>, cx: &mut App) {
        self.following = None;
        self.conflict.on_disk = on_disk;
        let was = std::mem::replace(&mut self.on_disk, shows);
        if let Some(picture) = was.and_then(|was| was.picture) {
            // Later, since the window being updated isn't there to let go of it until then.
            cx.defer(move |cx| cx.drop_image(picture.image, None));
        }
        self.holds = Holds::of(&self.conflict);
        if self.is_only_on_disk() {
            self.replaced = None;
        }
    }
}

impl ConflictScreen {
    /// Gives `side` of the binary file at `path` its `answer`, or takes back the one the file has.
    /// Only one side can stay, so dismissing one accepts the other.
    pub(super) fn answer_binary(
        &mut self,
        path: &Path,
        side: ConflictSide,
        answer: Option<Answer>,
        cx: &mut Context<Self>,
    ) {
        let again = path.to_path_buf();
        let trusted = self.worktree.trusted_or_ask(cx, move |this, _, cx| {
            this.answer_binary(&again, side, answer, cx)
        });
        let file = self.files.iter_mut().find(|file| file.path == path);
        let Some(binary) = file.and_then(|file| file.binary.as_mut()) else {
            return;
        };
        if !trusted {
            return;
        }
        let of = |given: &Given| matches!(given, Given::Answer(at, ..) if at == path);
        self.given.retain(|given| !of(given));
        let worktree = self.worktree.path.clone();
        let Some(answer) = answer else {
            let had = binary.before();
            let shows = preview(&had);
            binary.put(had.clone(), shows, cx);
            return self.worktree.projects.update(cx, |projects, cx| {
                projects.reopen_conflict(&worktree, path, Some(had), cx)
            });
        };
        let taken = match answer {
            Answer::Accepted => side,
            Answer::Dismissed => other(side),
        };
        binary.take(taken, cx);
        self.given.push(Given::Answer(path.to_path_buf(), 0, taken));
        self.worktree.projects.update(cx, |projects, cx| {
            projects.take_side(&worktree, path, taken, cx)
        });
    }

    /// Reads each binary file from the disk again, since another program can replace one.
    pub(super) fn follow_binaries(&mut self, cx: &mut Context<Self>) {
        // What's on disk is from before an answer that's still being written.
        if self.worktree.state.read(cx).is_writing() {
            return;
        }
        let worktree = self.worktree.clone();
        for file in &mut self.files {
            let path = file.path.clone();
            let Some(binary) = &mut file.binary else {
                continue;
            };
            let read = (worktree.projects).update(cx, |projects, cx| {
                projects.read_on_disk(&worktree.path, &path, cx)
            });
            let was = binary.conflict.on_disk.clone();
            binary.following = Some(cx.spawn(async move |this, cx| {
                // The backend reports a failure.
                let Some(on_disk) = read.await.ok().filter(|on_disk| *on_disk != was) else {
                    return;
                };
                let (on_disk, shows) = cx
                    .background_spawn(async move {
                        let shows = preview(&on_disk);
                        (on_disk, shows)
                    })
                    .await;
                this.update(cx, |this, cx| {
                    let file = this.files.iter_mut().find(|file| file.path == path);
                    if let Some(binary) = file.and_then(|file| file.binary.as_mut()) {
                        binary.put(on_disk, shows, cx);
                        cx.notify();
                    }
                })
                .ok();
            }));
        }
    }

    /// Lets go of the pictures, which GPUI keeps until it's told to.
    pub(super) fn drop_pictures(&mut self, cx: &mut App) {
        let binaries = self.files.iter().filter_map(|file| file.binary.as_ref());
        for image in binaries.flat_map(BinaryFile::images) {
            cx.drop_image(image, None);
        }
    }
}

#[cfg(test)]
mod tests;
