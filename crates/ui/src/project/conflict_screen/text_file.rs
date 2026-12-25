//! A file settled by its lines: the editor that shows its two sides and its result, and the saves
//! that follow its answers.

use std::path::Path;

use components::StepBar;
use gpui::{App, AppContext as _, Context, Entity, Subscription, Task, Window};
use model::{ConflictDocuments, Document, DocumentEvent};
use theme::WindowTheme;

use super::{
    BAR_ROOM, ConflictScreen,
    file::{Left, places},
};
use crate::{
    editor::{ConflictAnswered, ConflictsPassed, ConflictsSettled, Editor},
    project::shown_worktree::ShownWorktree,
};

pub(super) struct TextFile {
    pub document: Entity<Document>,
    pub editor: Entity<Editor>,
    /// Stages it once it's saved, after its last answer.
    pub settling: Option<Task<()>>,
    /// Puts it back as the merge left it.
    pub starting_over: Option<Task<()>>,
    /// Its text from before its answer deleted it, to come back with.
    pub deleted: Option<String>,
    _happened: [Subscription; 5],
}

impl TextFile {
    /// Without `sides`, its conflicts show inline.
    pub fn new(
        path: &Path,
        document: Entity<Document>,
        sides: Option<ConflictDocuments>,
        settled: bool,
        worktree: &ShownWorktree,
        window: &mut Window,
        cx: &mut Context<ConflictScreen>,
    ) -> Self {
        let editor = cx.new(|cx| {
            let room = StepBar::height(window.density(cx)) + BAR_ROOM;
            Editor::new(worktree.scope(), window, cx).on_conflict_screen(room)
        });
        let [answered, passed, saved] = [(); 3].map(|()| path.to_path_buf());
        let happened = [
            cx.observe(&editor, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &editor,
                window,
                move |screen, _, answer: &ConflictAnswered, window, cx| {
                    screen.answered(&answered, answer, window, cx)
                },
            ),
            cx.subscribe(&editor, move |screen, _, _: &ConflictsSettled, cx| {
                screen.follow_answers(&passed, cx)
            }),
            cx.subscribe(&editor, |screen, _, ConflictsPassed(step), cx| {
                screen.step(*step, cx)
            }),
            cx.subscribe(&document, move |screen, _, event, cx| {
                if let DocumentEvent::Saved = event {
                    screen.stage_again(&saved, cx)
                }
            }),
        ];
        let places = places(worktree, cx);
        editor.update(cx, |editor, cx| {
            editor.set_side_places(places, cx);
            editor.set_document(Some(document.clone()), cx);
            editor.set_conflicted(!settled, cx);
            editor.set_conflict_sides(sides, cx);
        });
        Self {
            document,
            editor,
            settling: None,
            starting_over: None,
            deleted: None,
            _happened: happened,
        }
    }

    pub fn is_starting_over(&self) -> bool {
        let starting_over = self.starting_over.as_ref();
        starting_over.is_some_and(|restart| !restart.is_ready())
    }

    /// Whether each of its conflicts has its answers, and then each marker left behind, which never
    /// does.
    pub fn answered(&self, cx: &App) -> Vec<bool> {
        let editor = self.editor.read(cx);
        let mut answered = editor.answered_conflicts();
        answered.resize(answered.len() + editor.stray_marker_count(), false);
        answered
    }

    pub fn left(&self, cx: &App) -> Left {
        let editor = self.editor.read(cx);
        let answered = editor.answered_conflicts();
        let waiting = answered.iter().filter(|answered| !**answered).count();
        match (waiting, editor.stray_marker_count()) {
            (0, 0) if self.is_missing(cx) => Left::Missing,
            (0, 0) if self.settling.is_some() => Left::Saving,
            (0, 0) => Left::Marking,
            (0, markers) => Left::Markers(markers),
            (waiting, _) => Left::Conflicts(waiting),
        }
    }

    /// Whether it's gone from the disk, and that's no answer to one of its sides deleting it.
    pub fn is_missing(&self, cx: &App) -> bool {
        !self.document.read(cx).is_editable()
            && self.editor.read(cx).answered_conflicts().is_empty()
    }

    /// Whether it can be started over: some of it, or all of it, was settled without an answer that
    /// can be taken back.
    pub fn starts_over(&self, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        editor.answered_conflicts().is_empty() || editor.stray_marker_count() > 0
    }
}
