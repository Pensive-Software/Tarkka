//! A file a merge or a rebase stopped on, as the conflict screen has it: how reading it went, and
//! the editor that shows its two sides and its result.

use std::path::PathBuf;

use components::StepBar;
use gpui::{App, AppContext, Context, Entity, SharedString, Subscription, Task, Window};
use model::{
    ConflictDocuments, ConflictedFile, Document, DocumentEvent, FileKey, Load, Opened, Source,
};
use theme::ActiveTheme;

use super::{BAR_ROOM, ConflictScreen, binary_file::BinaryFile};
use crate::{
    editor::{ConflictsPassed, Editor},
    project::shown_worktree::ShownWorktree,
};

pub(super) struct ConflictFile {
    pub path: PathBuf,
    /// None until it's this file's turn to be read.
    pub opened: Option<Load<Opened>>,
    pub editor: Entity<Editor>,
    /// Its sides and its result when it has no lines, which show in place of the editor.
    pub binary: Option<BinaryFile>,
    /// Stages it once it's saved, after its last answer.
    pub settling: Option<Task<()>>,
    /// Puts it back as the merge left it.
    pub starting_over: Option<Task<()>>,
    saves: Option<Subscription>,
    /// Its text from before its answer deleted it, to come back with.
    pub deleted: Option<String>,
    _editor_happened: [Subscription; 4],
}

pub(super) enum Left {
    Nothing,
    Conflicts(usize),
    /// To delete this many markers left behind.
    Markers(usize),
    /// To say that it's settled, for one with nothing left in it to answer.
    Marking,
    /// To say whether it's meant to be gone, for one that another program deleted.
    Missing,
    /// To save it and stage it, which happens by itself.
    Saving,
}

/// What reading a file gave. The sides are missing when Git couldn't give them.
pub(super) struct Read(Load<Opened>, Option<Sides>);

enum Sides {
    Text(ConflictDocuments),
    Binary(Box<BinaryFile>),
}

impl ConflictFile {
    pub fn new(
        path: PathBuf,
        worktree: &ShownWorktree,
        window: &mut Window,
        cx: &mut Context<ConflictScreen>,
    ) -> Self {
        let editor = cx.new(|cx| {
            let density = cx.density();
            let room = StepBar::height(density) + BAR_ROOM;
            Editor::new(worktree.scope(), window, cx).on_conflict_screen(room)
        });
        let editor_happened = [
            cx.observe(&editor, |_, _, cx| cx.notify()),
            cx.subscribe_in(&editor, window, ConflictScreen::answered),
            cx.subscribe(&editor, ConflictScreen::conflicts_settled),
            cx.subscribe(&editor, |screen, _, ConflictsPassed(step), cx| {
                screen.step(*step, cx)
            }),
        ];
        Self {
            path,
            opened: None,
            editor,
            binary: None,
            settling: None,
            starting_over: None,
            saves: None,
            deleted: None,
            _editor_happened: editor_happened,
        }
    }

    pub fn is_read(&self) -> bool {
        !matches!(self.opened, None | Some(Load::Loading))
    }

    /// Adds its folder when `others` include one of the same name.
    pub fn label<'a>(&self, others: impl IntoIterator<Item = &'a ConflictFile>) -> SharedString {
        let name = self.path.file_name();
        let same = others.into_iter().filter(|it| it.path.file_name() == name);
        let label = match same.count() {
            0 | 1 => name.unwrap_or_default().to_string_lossy(),
            _ => self.path.to_string_lossy(),
        };
        SharedString::from(label.into_owned())
    }

    pub fn is_starting_over(&self) -> bool {
        let starting_over = self.starting_over.as_ref();
        starting_over.is_some_and(|restart| !restart.is_ready())
    }

    pub fn is_settled(&self, worktree: &ShownWorktree, cx: &App) -> bool {
        let changes = worktree.changes(cx);
        // A settled file that ended up as the branch had it isn't among them.
        !(changes.file(&self.path)).is_some_and(|file| file.is_conflicted())
    }

    /// Whether each of its conflicts has its answers, and then each marker left behind, which never
    /// does. One with neither counts as one, answered once it's `settled`.
    pub fn answered(&self, settled: bool, cx: &App) -> Vec<bool> {
        let editor = self.editor.read(cx);
        let mut answered = editor.answered_conflicts();
        answered.resize(answered.len() + editor.stray_marker_count(), false);
        match answered.is_empty() {
            true => vec![settled],
            false => answered,
        }
    }

    /// `None` until it's read.
    pub fn left(&self, worktree: &ShownWorktree, cx: &App) -> Option<Left> {
        if self.is_settled(worktree, cx) {
            return Some(Left::Nothing);
        }
        self.opened.as_ref()?.ready()?;
        if let Some(binary) = &self.binary {
            return Some(match binary.is_missing() {
                true => Left::Missing,
                false => Left::Conflicts(1),
            });
        }
        let editor = self.editor.read(cx);
        let answered = editor.answered_conflicts();
        let waiting = answered.iter().filter(|answered| !**answered).count();
        Some(match (waiting, editor.stray_marker_count()) {
            (0, 0) if self.is_missing(cx) => Left::Missing,
            (0, 0) if self.settling.is_some() => Left::Saving,
            (0, 0) => Left::Marking,
            (0, markers) => Left::Markers(markers),
            (waiting, _) => Left::Conflicts(waiting),
        })
    }

    /// Whether it's gone from the disk, and that's no answer to one of its sides deleting it.
    pub fn is_missing(&self, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        let gone = |document: &Entity<Document>| !document.read(cx).is_editable();
        editor.document().is_some_and(gone) && editor.answered_conflicts().is_empty()
    }

    /// Whether it can be started over: some of it, or all of it, was settled without an answer that
    /// can be taken back.
    pub fn starts_over(&self, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        editor.document().is_some()
            && (editor.answered_conflicts().is_empty() || editor.stray_marker_count() > 0)
    }

    pub fn read(&mut self, worktree: &ShownWorktree, cx: &mut App) -> Task<Read> {
        self.opened = Some(Load::Loading);
        let key = FileKey {
            source: Source::Uncommitted,
            path: self.path.clone(),
        };
        let (opening, sides) = worktree.projects.update(cx, |projects, cx| {
            let sides = projects.open_conflict_sides(&worktree.path, &key.path, cx);
            (
                projects.open_document(worktree.path.clone(), key, cx),
                sides,
            )
        });
        cx.background_spawn(async move {
            // A failure is reported, and the conflicts show inline without the sides.
            let sides = sides.await.ok().map(|sides| match sides {
                ConflictedFile::Text(documents) => Sides::Text(documents),
                ConflictedFile::Binary(conflict) => {
                    Sides::Binary(Box::new(BinaryFile::new(conflict)))
                }
            });
            Read(opening.await, sides)
        })
    }

    pub fn show(&mut self, read: Read, worktree: &ShownWorktree, cx: &mut Context<ConflictScreen>) {
        let Read(opened, sides) = read;
        let (opened, sides) = match (opened, sides) {
            (_, Some(Sides::Binary(binary))) => {
                self.binary = Some(*binary);
                self.opened = Some(Load::Ready(Opened::Binary));
                return;
            }
            (Load::Ready(Opened::Binary), None) => (
                Load::Failed("Git couldn't read both of its sides".into()),
                None,
            ),
            (opened, Some(Sides::Text(sides))) => (opened, Some(sides)),
            (opened, None) => (opened, None),
        };
        let document = opened.document().cloned();
        let path = self.path.clone();
        self.saves = document.as_ref().map(|document| {
            cx.subscribe(document, move |screen, _, event, cx| {
                if let DocumentEvent::Saved = event {
                    screen.stage_again(&path, cx)
                }
            })
        });
        let settled = self.is_settled(worktree, cx);
        let places = places(worktree, cx);
        self.editor.update(cx, |editor, cx| {
            editor.set_side_places(places, cx);
            editor.set_document(document, cx);
            editor.set_conflicted(!settled, cx);
            editor.set_conflict_sides(sides, cx);
        });
        self.opened = Some(opened);
    }
}

/// Where ours comes from, then theirs.
pub(super) fn places(worktree: &ShownWorktree, cx: &App) -> Option<[SharedString; 2]> {
    let in_progress = worktree.changes(cx).in_progress.clone()?;
    Some(in_progress.sides(worktree.branch(cx).as_ref()))
}
