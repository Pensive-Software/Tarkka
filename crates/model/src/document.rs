//! A changed file open in the main view: its text, the committed text it's compared with, and,
//! for an uncommitted file, editing with undo and saving it back to the worktree.

mod blame;
mod diff;
mod history;
mod semantic;
mod syntax;
pub use diff::LinesStamp;
pub use syntax::SyntaxViewport;

use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::Result;
use futures::channel::oneshot;
use gpui::{App, Context, EventEmitter, Task};
use language::{Comment, Registry, Selection};
use text::{Rope, SourceId, SourceStamp, TextChange, TextEdit, TextSnapshot};

use crate::{
    Backend, FileKey, FileSource, FileVersions, GitBackend, LineDiff, Notice, Notices, Origin,
    Severity, Source, Ticket, Version, diff::line_ranges, generation::Generation, queue::Queue,
    save::Save,
};
use diff::DocumentDiff;
use history::{Edit, History};

pub enum DocumentEvent {
    /// One ordered text transaction; consumers must match its `before` stamp.
    Changed(TextChange),
    /// The text on disk now matches the document. The save `created` the file if it was gone, as when
    /// undo brings back the text of a deleted one.
    Saved { created: bool },
    /// The committed text or the file was read again and had changed. The diff for it isn't in yet.
    ReadAgain,
}

pub struct Document {
    worktree: PathBuf,
    key: FileKey,
    base_file: SideFile,
    new_file: SideFile,
    languages: Arc<Registry>,
    base: BaseText,
    text: Rope,
    text_source: SourceId,
    /// The file as last read or written, so a save can tell whether something else changed it.
    on_disk: Version,
    /// Counts edits, so a save knows which text it was for.
    revision: usize,
    saved_revision: usize,
    /// The last revision whose write failed.
    failed_revision: Option<usize>,
    disk_versions: Generation<DiskVersion>,
    reloads: Generation<Reload>,
    refreshes: Generation<Refresh>,
    /// Set when the file changed on disk since it was read, which stops saving until the
    /// document is reloaded or the file is overwritten.
    conflict: Option<Version>,
    diff: DocumentDiff,
    syntax: syntax::DocumentSyntax,
    semantic: semantic::DocumentSemantic,
    blame: blame::DocumentBlame,
    history: History,
    saves: Queue,
    save_timer: Option<Task<()>>,
    git: Backend<dyn GitBackend>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentSide {
    Base,
    New,
}

/// One immutable input for language work. Validate the text stamp, original source
/// context, presence and whole selection before publishing a result.
#[derive(Clone, Debug)]
pub struct DocumentSnapshot {
    pub text: TextSnapshot,
    pub source: FileSource,
    pub present: bool,
    pub language: Selection,
}

impl DocumentSnapshot {
    pub fn same_input(&self, other: &Self) -> bool {
        self.text.stamp() == other.text.stamp() && self.same_context(other)
    }
}

/// The file one side shows: where its text came from, and whether the file exists there.
struct SideFile {
    source: FileSource,
    present: bool,
}

impl SideFile {
    fn new(source: FileSource, version: &Version) -> Self {
        Self {
            source,
            present: *version != Version::Missing,
        }
    }
}

/// The committed text the diff compares with.
struct BaseText {
    text: Arc<str>,
    /// Immutable old side, with an identity independent of the editable side.
    snapshot: TextSnapshot,
    /// Where each line of `text` sits, for showing removed lines.
    lines: Vec<Range<usize>>,
}

impl BaseText {
    fn new(stamp: SourceStamp, text: String) -> Self {
        Self {
            snapshot: TextSnapshot::new(stamp, &Rope::from_str(&text)),
            lines: line_ranges(&text),
            text: text.into(),
        }
    }
}

/// An update to `on_disk`.
enum DiskVersion {}
enum Reload {}
enum Refresh {}

#[derive(PartialEq, Eq)]
struct ReloadStamp {
    revision: usize,
    disk: Ticket<DiskVersion>,
    reload: Ticket<Reload>,
}

/// The file on disk and the refresh request a read started at. Unlike text stamps, this also
/// distinguishes overlapping reads of identical bytes and metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RefreshStamp {
    disk: Ticket<DiskVersion>,
    request: Ticket<Refresh>,
}

impl EventEmitter<DocumentEvent> for Document {}

/// A file's text and diff, prepared off the UI thread for a [`Document`] to open with.
pub(crate) struct Contents {
    base_file: SideFile,
    new_file: SideFile,
    base: BaseText,
    text: Rope,
    on_disk: Version,
    diff: LineDiff,
}

impl Contents {
    /// The file read as `versions`, or `None` when either version is binary, since there are no
    /// lines to show. A deleted file is empty. Diffs the whole file, so it's slow on a big one.
    pub(crate) fn new(versions: FileVersions) -> Option<Self> {
        let base_file = SideFile::new(versions.old_source, &versions.old);
        let new_file = SideFile::new(versions.new_source, &versions.new);
        let base = match versions.old {
            Version::Text(text) => text,
            Version::Missing => String::new(),
            Version::Binary(_) => return None,
        };
        let (text, deleted) = match versions.new {
            Version::Text(text) => (text, false),
            Version::Missing => (String::new(), true),
            Version::Binary(_) => return None,
        };
        Some(Self {
            base_file,
            new_file,
            diff: LineDiff::new(&base, &text),
            text: Rope::from_str(&text),
            on_disk: if deleted {
                Version::Missing
            } else {
                Version::Text(text)
            },
            base: BaseText::new(
                SourceStamp {
                    source: SourceId::default(),
                    revision: 0,
                },
                base,
            ),
        })
    }
}

impl Document {
    pub(crate) fn new(
        worktree: PathBuf,
        key: FileKey,
        contents: Contents,
        languages: Arc<Registry>,
        git: Backend<dyn GitBackend>,
    ) -> Self {
        Self {
            worktree,
            key,
            base_file: contents.base_file,
            new_file: contents.new_file,
            languages,
            base: contents.base,
            on_disk: contents.on_disk,
            text: contents.text,
            text_source: SourceId::default(),
            revision: 0,
            saved_revision: 0,
            failed_revision: None,
            disk_versions: Generation::default(),
            reloads: Generation::default(),
            refreshes: Generation::default(),
            conflict: None,
            diff: DocumentDiff::new(contents.diff),
            syntax: syntax::DocumentSyntax::default(),
            semantic: semantic::DocumentSemantic::default(),
            blame: blame::DocumentBlame::default(),
            history: History::default(),
            saves: Queue::notifying_when_idle(),
            save_timer: None,
            git,
        }
    }

    pub fn key(&self) -> &FileKey {
        &self.key
    }

    pub fn path(&self) -> &Path {
        &self.key.path
    }

    /// Whether it can change: an uncommitted file can, unless it's deleted, and a commit's can't.
    pub fn is_editable(&self) -> bool {
        self.key.source == Source::Uncommitted && self.on_disk != Version::Missing
    }

    pub fn text(&self) -> &Rope {
        &self.text
    }

    /// Lines in the text. A deleted file has none, though its rope holds one empty line.
    pub fn line_count(&self) -> usize {
        if !self.is_editable() && self.text.len_bytes() == 0 {
            0
        } else {
            self.text.len_lines()
        }
    }

    /// A cheap immutable view of the existing editable/new rope, without a second buffer.
    pub fn snapshot(&self) -> TextSnapshot {
        TextSnapshot::new(self.text_stamp(), &self.text)
    }

    /// The immutable committed/old side. Base refreshes advance only this source's revision.
    pub fn base_snapshot(&self) -> TextSnapshot {
        self.base.snapshot.clone()
    }

    /// The text of `side`: the committed text, or the one that edits change.
    pub fn side_text(&self, side: DocumentSide) -> &Rope {
        match side {
            DocumentSide::Base => self.base.snapshot.rope(),
            DocumentSide::New => &self.text,
        }
    }

    /// Resolves each original path independently, including missing/empty sides.
    pub fn source_snapshot(&self, side: DocumentSide) -> DocumentSnapshot {
        let (text, file) = match side {
            DocumentSide::Base => (self.base_snapshot(), &self.base_file),
            DocumentSide::New => (self.snapshot(), &self.new_file),
        };
        DocumentSnapshot {
            text,
            language: self.languages.resolve(&file.source.path.to_string_lossy()),
            source: file.source.clone(),
            present: file.present,
        }
    }

    /// How the file's language writes a comment, if it has a way.
    pub fn comment(&self) -> Option<Comment> {
        let path = self.new_file.source.path.to_string_lossy();
        self.languages
            .comment(&self.languages.resolve(&path).language)
    }

    pub(crate) fn set_languages(&mut self, languages: Arc<Registry>, cx: &mut Context<Self>) {
        self.languages = languages;
        self.invalidate_syntax(DocumentSide::Base);
        self.invalidate_syntax(DocumentSide::New);
        self.check_language_server(cx);
        cx.notify();
    }

    fn text_stamp(&self) -> SourceStamp {
        SourceStamp {
            source: self.text_source.clone(),
            revision: self.revision,
        }
    }

    /// The source bytes of a committed line, without its line ending.
    pub fn base_line_range(&self, index: usize) -> Option<Range<usize>> {
        self.base.lines.get(index).cloned()
    }

    /// The `index`th line of the committed text, without its line ending.
    pub fn base_line(&self, index: usize) -> &str {
        self.base_line_range(index)
            .map_or("", |range| &self.base.text[range])
    }

    /// Whether either side has the file.
    pub fn exists(&self) -> bool {
        self.base_file.present || self.new_file.present
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// Whether a save is queued or running. Dropping the document would cancel it.
    pub fn is_saving(&self) -> bool {
        self.saves.is_busy()
    }

    /// Drops the save auto-save is waiting to make, for a file about to be deleted. The edits
    /// stay unsaved, and the next one waits again.
    pub fn cancel_pending_save(&mut self) {
        self.save_timer = None;
    }

    /// Whether the file changed on disk while it had edits, so saving would overwrite someone
    /// else's change.
    pub fn has_conflict(&self) -> bool {
        self.conflict.is_some()
    }

    /// Whether these edits couldn't be saved when that was last tried. After a failed write, typing
    /// more makes them worth another try. After a change on disk it doesn't.
    pub fn failed_to_save(&self) -> bool {
        self.has_conflict() || self.failed_revision == Some(self.revision)
    }

    /// Replaces the bytes in `range` with `text`. Typing or deleting next to the last edit joins
    /// its undo step until [`Self::break_undo_group`]. Returns the change it made, if it made one,
    /// before [`DocumentEvent::Changed`] gives it to everyone.
    ///
    /// Panics for reversed, out-of-bounds or non-UTF-8-boundary ranges. Validate untrusted
    /// ranges with `text::validate_range` before calling this editing boundary.
    pub fn edit(
        &mut self,
        range: Range<usize>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<TextChange> {
        if !self.is_editable() {
            return None;
        }
        self.replace(range, text, cx)
    }

    fn replace(
        &mut self,
        range: Range<usize>,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<TextChange> {
        text::validate_range(&self.text, &range).expect("edits use valid UTF-8 byte ranges");
        if range.is_empty() && text.is_empty() {
            return None;
        }
        let (edit, change) = Edit::apply(&mut self.text, range, text);
        self.history.record(edit);
        Some(self.changed(vec![change], cx))
    }

    /// Replaces each range with its text, as one undo step and one revision. The ranges are in
    /// the text as it is before the call, in order and apart, and as valid as [`Self::edit`]'s.
    /// Returns what that does.
    pub fn edit_all(
        &mut self,
        edits: &[(Range<usize>, &str)],
        cx: &mut Context<Self>,
    ) -> Option<TextChange> {
        if !self.is_editable() {
            return None;
        }
        let (mut step, mut changes) = (Vec::new(), Vec::new());
        // How far the edits so far moved the text after them.
        let (mut added, mut removed) = (0, 0);
        for (range, text) in edits {
            if range.is_empty() && text.is_empty() {
                continue;
            }
            let moved = range.start + added - removed..range.end + added - removed;
            text::validate_range(&self.text, &moved).expect("edits use valid UTF-8 byte ranges");
            let (edit, change) = Edit::apply(&mut self.text, moved, text);
            step.push(edit);
            changes.push(change);
            added += text.len();
            removed += range.len();
        }
        if step.is_empty() {
            return None;
        }
        self.history.record_step(step);
        Some(self.changed(changes, cx))
    }

    /// Starts a new undo step with the next edit, as moving the cursor does.
    pub fn break_undo_group(&mut self) {
        self.history.break_group();
    }

    /// Reverts the last undo step. Returns where the cursor goes: the end of what it restored.
    pub fn undo(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        let step = self.history.undo()?;
        let mut cursor: Option<usize> = None;
        let mut changes = Vec::with_capacity(step.len());
        for edit in step.iter().rev() {
            let range = edit.start..edit.start + edit.new.len();
            let (_, change) = Edit::apply(&mut self.text, range, &edit.old);
            changes.push(change);
            let end = edit.start + edit.old.len();
            // Text restored at or before the cursor moves it along.
            let moved = cursor.map(|cursor| {
                if edit.start <= cursor {
                    (cursor + edit.old.len()).saturating_sub(edit.new.len())
                } else {
                    cursor
                }
            });
            cursor = Some(moved.map_or(end, |moved| moved.max(end)));
        }
        let cursor = cursor.unwrap_or(0);
        self.changed(changes, cx);
        Some(cursor)
    }

    /// Applies the last step undone again. Returns where the cursor goes.
    pub fn redo(&mut self, cx: &mut Context<Self>) -> Option<usize> {
        let step = self.history.redo()?;
        let mut cursor = 0;
        let mut changes = Vec::with_capacity(step.len());
        for edit in step {
            let range = edit.start..edit.start + edit.old.len();
            let (_, change) = Edit::apply(&mut self.text, range, &edit.new);
            changes.push(change);
            cursor = edit.start + edit.new.len();
        }
        self.changed(changes, cx);
        Some(cursor)
    }

    fn changed(&mut self, edits: Vec<TextEdit>, cx: &mut Context<Self>) -> TextChange {
        let before = self.text_stamp();
        let after = before.next();
        self.revision = after.revision;
        let change = TextChange {
            before,
            after,
            edits,
        };
        self.record_syntax_change(&change);
        self.follow_syntax(&change);
        self.semantic_changed(&change, cx);
        cx.emit(DocumentEvent::Changed(change.clone()));
        self.rediff(cx);
        change
    }

    /// Saves once `delay` passes without another call, as auto-save does while typing.
    pub fn save_after(&mut self, delay: Duration, cx: &mut Context<Self>) {
        self.save_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| this.save(cx)).ok();
        }));
    }

    /// Writes the text to the worktree, off the UI thread, unless the file changed on disk since
    /// it was read. One write runs at a time, and a save asked for meanwhile follows it.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        self.save_timer = None;
        if !self.is_dirty() || self.conflict.is_some() {
            return;
        }
        // A save checks again when it starts, so the ones queued behind a save that wrote
        // everything find nothing to do.
        self.saves.push(
            async move |this, cx| {
                let Ok(Some((revision, write))) = this.update(cx, |this, cx| this.write(cx)) else {
                    return;
                };
                let result = write.await;
                this.update(cx, |this, cx| this.written(revision, result, cx))
                    .ok();
            },
            cx,
        );
    }

    /// [`Self::save`], then whether every edit is on disk once that's done. It isn't when the
    /// file changed on disk, the write failed, or more was typed meanwhile.
    pub fn saved(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        self.save(cx);
        self.finish_saves(cx)
    }

    /// Whether every edit is on disk, once the saves under way are done.
    pub(crate) fn finish_saves(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        let (done, saved) = oneshot::channel();
        self.saves.push(
            async move |this, cx| {
                let clean = this.read_with(cx, |this, _| !this.is_dirty());
                done.send(clean.unwrap_or(false)).ok();
            },
            cx,
        );
        cx.background_executor()
            .spawn(async move { saved.await.unwrap_or(false) })
    }

    /// Starts writing the text, unless it's saved or the file changed on disk. Returns the
    /// revision it writes.
    fn write(&mut self, cx: &mut Context<Self>) -> Option<(usize, Task<Result<Save<Version>>>)> {
        if !self.is_dirty() || self.conflict.is_some() {
            return None;
        }
        let title = format!("Couldn't save {}", self.key.path.display());
        let write = self.git.call(title, self.writing(), cx);
        Some((self.revision, write))
    }

    /// Writes the text as the app quits, when only work off the UI thread still runs and nobody
    /// sees a failure. Leaves out edits that failed to save, and a file being saved, since two
    /// writes at once could end with the older one.
    pub fn save_at_quit(&self, cx: &App) -> Task<()> {
        if !self.is_dirty() || self.failed_to_save() || self.is_saving() {
            return Task::ready(());
        }
        self.git.last_call(self.writing(), cx)
    }

    /// What writes the text as it is now, unless the file changed on disk since it was read.
    fn writing(
        &self,
    ) -> impl FnOnce(&(dyn GitBackend + 'static)) -> Result<Save<Version>> + Send + 'static {
        let text = self.text.to_string();
        let expected = self.on_disk.clone();
        let (worktree, path) = (self.worktree.clone(), self.key.path.clone());
        move |git| {
            let on_disk = git.read_file(&worktree, &path)?;
            if on_disk != expected {
                return Ok(Save::ChangedOnDisk(on_disk));
            }
            git.write_file(&worktree, &path, text.as_bytes())?;
            Ok(Save::Written(text))
        }
    }

    fn written(&mut self, revision: usize, result: Result<Save<Version>>, cx: &mut Context<Self>) {
        match result {
            Ok(Save::Written(text)) => {
                let created = self.on_disk == Version::Missing;
                self.set_on_disk(Version::Text(text));
                self.saved_revision = revision;
                self.semantic_saved();
                cx.emit(DocumentEvent::Saved { created });
            }
            Ok(Save::ChangedOnDisk(on_disk)) => {
                self.conflict = Some(on_disk);
                Notices::post(self.conflict_notice(), cx);
            }
            // The backend reported it.
            Err(_) => self.failed_revision = Some(revision),
        }
        cx.notify();
    }

    fn conflict_notice(&self) -> Notice {
        Notice {
            severity: Severity::Error,
            origin: Origin::Git,
            title: format!(
                "{} changed on disk, so your edits weren't saved",
                self.key.path.display()
            )
            .into(),
            detail: None,
        }
    }

    /// Lets go of the edits that aren't saved at once, then takes the text on disk as one undo step,
    /// which clears its conflict.
    pub fn revert(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.key.source != Source::Uncommitted {
            return Task::ready(());
        }
        self.cancel_pending_save();
        self.saved_revision = self.revision;
        cx.notify();
        self.reloads.advance();
        let stamp = self.reload_stamp();
        let (worktree, path) = (self.worktree.clone(), self.key.path.clone());
        let title = format!("Couldn't read {}", self.key.path.display());
        let read = self
            .git
            .call(title, move |git| git.read_file(&worktree, &path), cx);
        cx.spawn(async move |this, cx| {
            let Ok(on_disk) = read.await else {
                return;
            };
            this.update(cx, |this, cx| this.finish_reload(stamp, on_disk, cx))
                .ok();
        })
    }

    fn reload_stamp(&self) -> ReloadStamp {
        ReloadStamp {
            revision: self.revision,
            disk: self.disk_versions.current(),
            reload: self.reloads.current(),
        }
    }

    fn finish_reload(&mut self, stamp: ReloadStamp, on_disk: Version, cx: &mut Context<Self>) {
        if stamp == self.reload_stamp() && !self.saves.is_busy() {
            self.take_disk_text(on_disk, cx);
        }
    }

    /// Writes the text even though the file changed on disk.
    pub fn overwrite(&mut self, cx: &mut Context<Self>) {
        if let Some(current) = self.conflict.take() {
            self.set_on_disk(current);
            self.save(cx);
        }
    }

    /// Marks the newest requested versions read.
    pub(crate) fn start_refresh(&mut self) -> RefreshStamp {
        self.refreshes.advance();
        self.refresh_stamp()
    }

    fn refresh_stamp(&self) -> RefreshStamp {
        RefreshStamp {
            disk: self.disk_versions.current(),
            request: self.refreshes.current(),
        }
    }

    /// Follows a new committed text and the file on disk, as after the changes are read again.
    /// Edits that aren't saved are kept. `stamp` is [`Self::start_refresh`] from before the read, so
    /// a read that a save or another read overtook doesn't roll the text back.
    pub(crate) fn refresh(
        &mut self,
        stamp: RefreshStamp,
        versions: FileVersions,
        cx: &mut Context<Self>,
    ) {
        if stamp != self.refresh_stamp() || self.saves.is_busy() {
            return;
        }
        self.base_file = SideFile::new(versions.old_source, &versions.old);
        self.new_file = SideFile::new(versions.new_source, &versions.new);
        let base = match versions.old {
            Version::Text(text) => text,
            _ => String::new(),
        };
        let on_disk = versions.new;
        if *self.base.text != *base {
            self.base = BaseText::new(self.base.snapshot.stamp().next(), base);
            self.rediff(cx);
            cx.emit(DocumentEvent::ReadAgain);
        }
        if !self.is_dirty() && on_disk != self.on_disk {
            self.take_disk_text(on_disk, cx);
        }
        self.invalidate_syntax(DocumentSide::Base);
        self.invalidate_syntax(DocumentSide::New);
        self.check_language_server(cx);
        // Retire the request even when it only updated base or source metadata.
        self.refreshes.advance();
        cx.notify();
    }

    fn set_on_disk(&mut self, on_disk: Version) {
        let was_present = self.new_file.present;
        self.new_file.present = on_disk != Version::Missing;
        if self.new_file.present != was_present {
            self.invalidate_syntax(DocumentSide::New);
        }
        self.on_disk = on_disk;
        self.disk_versions.advance();
    }

    fn take_disk_text(&mut self, on_disk: Version, cx: &mut Context<Self>) {
        let text = match &on_disk {
            Version::Text(text) => text.as_str(),
            Version::Missing => "",
            Version::Binary(_) => return,
        };
        self.conflict = None;
        if self.text != text {
            // One precise replacement, leaving shared prefix/suffix bytes untouched. Compare
            // scalars so a shared leading UTF-8 byte cannot split a multibyte character.
            let start: usize = self
                .text
                .chars()
                .zip(text.chars())
                .take_while(|(old, new)| old == new)
                .map(|(char, _)| char.len_utf8())
                .sum();
            let tail = self.text.byte_slice(start..);
            let suffix: usize = tail
                .chars_at(tail.len_chars())
                .reversed()
                .zip(text[start..].chars().rev())
                .take_while(|(old, new)| old == new)
                .map(|(char, _)| char.len_utf8())
                .sum();
            self.history.break_group();
            self.replace(
                start..self.text.len_bytes() - suffix,
                &text[start..text.len() - suffix],
                cx,
            );
            self.history.break_group();
            cx.emit(DocumentEvent::ReadAgain);
        }
        self.set_on_disk(on_disk);
        self.saved_revision = self.revision;
        self.check_language_server(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests;
