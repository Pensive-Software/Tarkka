//! The conflict screen's mocks, on the dotfiles sample: merging its laptop branch stops on two
//! conflicts in one file, one in another, and a file laptop deleted.

use components::Answer;
use gpui::{AnyView, App, Context, Window};
use mock::Mock;
use model::{
    ConflictSide,
    fixtures::{self, DOTFILES},
};
use theme::Theme;

use super::{ConflictScreen, file::ConflictFile};
use crate::{
    mock_window,
    project::{ProjectView, mocks::framed_on},
};

impl ConflictScreen {
    /// Gives a side of the shown file's `conflict`th conflict its answer, as clicking it does.
    fn answer(&self, conflict: usize, side: ConflictSide, answer: Answer, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor() {
            editor.update(cx, |editor, cx| {
                editor.answer(conflict, side, Some(answer), cx);
                editor.land_lines();
            });
        }
    }

    /// Accepts both sides of every conflict, but for the file theirs deletes, which it deletes.
    fn settle_all(&mut self, cx: &mut Context<Self>) {
        let editors: Vec<_> = self.files.iter().map(|file| file.editor.clone()).collect();
        for (at, editor) in editors.into_iter().enumerate() {
            let deleted = self.files[at].path.ends_with(".wezterm.lua");
            editor.update(cx, |editor, cx| {
                for conflict in 0..editor.answered_conflicts().len() {
                    editor.answer(conflict, ConflictSide::Theirs, Some(Answer::Accepted), cx);
                    if !deleted {
                        editor.answer(conflict, ConflictSide::Ours, Some(Answer::Accepted), cx);
                    }
                }
                editor.land_lines();
            });
        }
    }
}

pub(in crate::project) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("conflict_screen", "opened", |window, cx| {
            on_screen(".gitconfig", |_, _| {}, window, cx)
        }),
        // The first conflict answered with theirs, the next one waiting for ours.
        mock_window::mock("conflict_screen", "partway", |window, cx| {
            let answer = |screen: &mut ConflictScreen, cx: &mut Context<ConflictScreen>| {
                screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
                screen.answer(0, ConflictSide::Ours, Answer::Dismissed, cx);
                screen.answer(1, ConflictSide::Theirs, Answer::Accepted, cx);
            };
            on_screen(".gitconfig", answer, window, cx)
        }),
        // Its last answer settles the file, which marks the step to the next one.
        mock_window::mock("conflict_screen", "settled_light", |window, cx| {
            cx.set_global(Theme::tarkka_light());
            let answer = |screen: &mut ConflictScreen, cx: &mut Context<ConflictScreen>| {
                screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
                screen.answer(0, ConflictSide::Ours, Answer::Accepted, cx);
            };
            on_screen(".tmux.conf", answer, window, cx)
        }),
        mock_window::mock("conflict_screen", "deleted_on_theirs", |window, cx| {
            on_screen(".wezterm.lua", |_, _| {}, window, cx)
        }),
        mock_window::mock("conflict_screen", "deletes_the_file", |window, cx| {
            let answer = |screen: &mut ConflictScreen, cx: &mut Context<ConflictScreen>| {
                screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
            };
            on_screen(".wezterm.lua", answer, window, cx)
        }),
        mock_window::mock("conflict_screen", "keeps_the_file", |window, cx| {
            let answer = |screen: &mut ConflictScreen, cx: &mut Context<ConflictScreen>| {
                screen.answer(0, ConflictSide::Ours, Answer::Accepted, cx);
            };
            on_screen(".wezterm.lua", answer, window, cx)
        }),
        // Every file settled, so the last step commits the merge.
        mock_window::mock("conflict_screen", "ready_to_commit", |window, cx| {
            on_screen(".gitconfig", |screen, cx| screen.settle_all(cx), window, cx)
        }),
        mock_window::mock("conflict_screen", "abort_armed", |window, cx| {
            let arm = |screen: &mut ConflictScreen, cx: &mut Context<ConflictScreen>| {
                screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
                screen.arm_abort(cx);
            };
            on_screen(".gitconfig", arm, window, cx)
        }),
    ]
}

/// The screen of laptop's merge into main, on the file at `path`, once `then` has been done there.
fn on_screen(
    path: &'static str,
    then: fn(&mut ConflictScreen, &mut Context<ConflictScreen>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let setup = move |view: &mut ProjectView, window: &mut Window, cx: &mut Context<_>| {
        view.resolve_conflicts(Some(path.into()), window, cx);
        let screen = view.conflict_screen().expect("the merge stopped").clone();
        let mut done = false;
        cx.observe(&screen, move |_, screen, cx| {
            let read = screen.read(cx).files.iter().all(ConflictFile::is_read);
            if read && !done {
                done = true;
                screen.update(cx, then);
            }
        })
        .detach();
    };
    framed_on(fixtures::merging_projects(cx), DOTFILES, setup, window, cx)
}
