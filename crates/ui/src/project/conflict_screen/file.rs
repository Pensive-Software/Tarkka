//! A file a merge stopped on, as the conflict screen has it: how reading it went, and the editor
//! that shows its two sides and its result.

use std::path::PathBuf;

use components::StepBar;
use gpui::{App, AppContext, Context, Entity, SharedString, Subscription, Task, Window};
use model::{ConflictDocuments, ConflictSide, DocumentEvent, FileKey, Load, Opened, Source};
use theme::ActiveTheme;

use super::{BAR_ROOM, ConflictScreen};
use crate::{editor::Editor, project::shown_worktree::ShownWorktree};

pub(super) struct ConflictFile {
    pub path: PathBuf,
    /// None until it's this file's turn to be read.
    pub opened: Option<Load<Opened>>,
    pub editor: Entity<Editor>,
    /// Stages it once it's saved, after its last answer.
    pub settling: Option<Task<()>>,
    /// Follows its document's saves.
    saves: Option<Subscription>,
    /// Its text from before its answer deleted it, to come back with.
    pub deleted: Option<String>,
}

/// A file as it was read: its text, then both of its sides unless Git couldn't give them.
pub(super) struct Read(Load<Opened>, Option<ConflictDocuments>);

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
        Self {
            path,
            opened: None,
            editor,
            settling: None,
            saves: None,
            deleted: None,
        }
    }

    pub fn is_read(&self) -> bool {
        !matches!(self.opened, None | Some(Load::Loading))
    }

    /// Its name, after the folder it's in when `others` include one of the same name.
    pub fn label<'a>(&self, others: impl IntoIterator<Item = &'a ConflictFile>) -> SharedString {
        let name = self.path.file_name();
        let same = others.into_iter().filter(|it| it.path.file_name() == name);
        let label = match same.count() {
            0 | 1 => name.unwrap_or_default().to_string_lossy(),
            _ => self.path.to_string_lossy(),
        };
        SharedString::from(label.into_owned())
    }

    /// Whether Git still has it as conflicted.
    pub fn is_settled(&self, worktree: &ShownWorktree, cx: &App) -> bool {
        let changes = worktree.changes(cx);
        // A settled file that ended up as the branch had it isn't among them.
        !(changes.file(&self.path)).is_some_and(|file| file.is_conflicted())
    }

    /// Whether each of its conflicts has its answers. One with none to answer one at a time counts
    /// as one, answered once it's `settled`.
    pub fn answered(&self, settled: bool, cx: &App) -> Vec<bool> {
        let answered = self.editor.read(cx).answered_conflicts();
        match answered.is_empty() {
            true => vec![settled],
            false => answered,
        }
    }

    /// Whether it's conflicted without a conflict to answer, such as one put right in another
    /// program.
    pub fn nothing_to_answer(&self, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        self.opened.as_ref().is_some_and(|it| it.ready().is_some())
            && editor.answered_conflicts().is_empty()
            && editor.deleted_side(cx).is_none()
    }

    /// The side that deleted it, while the other kept it.
    pub fn deleted_side(&self, cx: &App) -> Option<ConflictSide> {
        self.editor.read(cx).deleted_side(cx)
    }

    /// Reads its text and both of its sides.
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
            Read(opening.await, sides.await.ok().flatten())
        })
    }

    /// Shows what was `read`.
    pub fn show(&mut self, read: Read, worktree: &ShownWorktree, cx: &mut Context<ConflictScreen>) {
        let Read(opened, sides) = read;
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

/// Where each side of the merge comes from, ours then theirs.
pub(super) fn places(worktree: &ShownWorktree, cx: &App) -> Option<[SharedString; 2]> {
    let in_progress = worktree.changes(cx).in_progress.clone()?;
    Some(in_progress.sides(worktree.branch(cx).as_ref()))
}
