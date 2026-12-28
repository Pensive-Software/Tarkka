//! A file with no lines to settle it by, such as a picture, as one conflict over all of it.
//! Accepting a side writes the file as that side has it and settles it, so which side has its
//! answer is read back from what's on disk.

use std::{path::Path, sync::Arc};

use components::{Answer, Preview};
use gpui::{App, AppContext as _, Context, RenderImage, Task};
use model::{BinaryConflict, ConflictSide, Rope, Version, conflicts};

use super::{ConflictScreen, file::Left, settling::Given};
use crate::{
    editor::accepted_side,
    picture::{let_go, picture},
};

/// A picture with a longer side than this many pixels is shrunk to it, which saves memory. The conflict
/// screen shows pictures small enough that the shrunk one is still sharp.
const LONGEST: u32 = 1024;

pub(super) struct BinaryFile {
    conflict: BinaryConflict,
    ours: Option<Preview>,
    theirs: Option<Preview>,
    on_disk: Option<Preview>,
    holds: Holds,
    /// As Git had it when its changes were last read, like the text of a file.
    pub settled: bool,
    /// What was on disk before an answer went over it, when neither side has it: someone's own, or
    /// text Git merged.
    replaced: Option<Version>,
    /// Reads the file again after something changed in the worktree.
    pub following: Option<Task<()>>,
}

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
    /// Draws a preview of each side, so call it off the UI thread.
    pub fn new(conflict: BinaryConflict) -> Self {
        Self {
            ours: preview(&conflict.ours),
            theirs: preview(&conflict.theirs),
            on_disk: preview(&conflict.on_disk),
            holds: Holds::of(&conflict),
            settled: false,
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

    pub fn left(&self) -> Left {
        match self.holds {
            Holds::Nothing => Left::Missing,
            Holds::Own => Left::Own,
            Holds::Side(_) | Holds::Markers => Left::Conflicts(1),
        }
    }

    /// What the result has: the file once it's settled, and before that only someone's own, since
    /// what's there otherwise is as the merge left it.
    pub fn result(&self) -> Option<&Preview> {
        self.on_disk
            .as_ref()
            .filter(|_| self.settled || self.is_own())
    }

    /// Someone's own file dismisses both sides.
    pub fn answer(&self, side: ConflictSide) -> Option<Answer> {
        self.settled.then(|| match self.holds == Holds::Side(side) {
            true => Answer::Accepted,
            false => Answer::Dismissed,
        })
    }

    pub fn is_own(&self) -> bool {
        self.holds == Holds::Own
    }

    fn is_only_on_disk(&self) -> bool {
        matches!(self.holds, Holds::Own | Holds::Markers)
    }

    /// How the file came out: accepted when there is one, and dismissed when it's deleted. `None`
    /// until it's settled.
    pub fn outcome(&self) -> Option<Answer> {
        self.settled.then(|| match self.result() {
            Some(_) => Answer::Accepted,
            None => Answer::Dismissed,
        })
    }

    pub fn was_deleted_on(&self, side: ConflictSide) -> bool {
        *self.conflict.side(side) == Version::Missing
    }

    pub fn images(&self) -> impl Iterator<Item = Arc<RenderImage>> {
        let previews = [&self.ours, &self.theirs, &self.on_disk];
        let pictures = (previews.into_iter().flatten()).filter_map(|it| it.picture.as_ref());
        pictures.map(|picture| picture.image.clone())
    }

    /// What taking the answer back writes.
    fn before(&self) -> Version {
        match &self.replaced {
            Some(replaced) => replaced.clone(),
            None if self.is_only_on_disk() => self.conflict.on_disk.clone(),
            None => self.conflict.as_merged().clone(),
        }
    }

    fn take(&mut self, side: ConflictSide, cx: &mut App) {
        if self.is_only_on_disk() {
            self.replaced = Some(self.conflict.on_disk.clone());
        }
        let shows = self.side(side).cloned();
        self.put(self.conflict.side(side).clone(), shows, cx);
    }

    fn put(&mut self, on_disk: Version, shows: Option<Preview>, cx: &mut App) {
        self.following = None;
        self.conflict.on_disk = on_disk;
        let was = std::mem::replace(&mut self.on_disk, shows);
        if let Some(picture) = was.and_then(|was| was.picture) {
            let_go(picture.image, cx);
        }
        self.holds = Holds::of(&self.conflict);
        if self.is_only_on_disk() {
            self.replaced = None;
        }
    }
}

/// Decodes the picture in `version`, or gives `None` when `version` has no file. Decoding is slow, so
/// call this off the UI thread.
fn preview(version: &Version) -> Option<Preview> {
    let bytes = version.bytes()?;
    Some(Preview {
        picture: picture(bytes, LONGEST),
        bytes: bytes.len(),
    })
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
        if !trusted {
            return;
        }
        let of = |given: &Given| matches!(given, Given::Answer(at, ..) if at == path);
        self.round.given.retain(|given| !of(given));
        let Some(binary) = self.round.binary_mut(path) else {
            return;
        };
        let worktree = self.worktree.path.clone();
        let Some(answer) = answer else {
            let had = binary.before();
            let shows = preview(&had);
            binary.put(had.clone(), shows, cx);
            return self.worktree.projects.update(cx, |projects, cx| {
                projects.reopen_conflict(&worktree, path, Some(had), cx)
            });
        };
        let taken = accepted_side(side, answer);
        binary.take(taken, cx);
        self.round
            .given
            .push(Given::Answer(path.to_path_buf(), 0, taken));
        self.worktree.projects.update(cx, |projects, cx| {
            projects.take_side(&worktree, path, taken, cx)
        });
    }

    pub(super) fn follow_binaries(&mut self, cx: &mut Context<Self>) {
        // What's on disk is from before an answer that's still being written.
        if self.worktree.state.read(cx).is_writing() {
            return;
        }
        let worktree = self.worktree.clone();
        for file in &mut self.round.files {
            let path = file.path.clone();
            let Some(binary) = file.binary_mut() else {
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
                    if let Some(binary) = this.round.binary_mut(&path) {
                        binary.put(on_disk, shows, cx);
                        cx.notify();
                    }
                })
                .ok();
            }));
        }
    }
}

#[cfg(test)]
mod tests;
