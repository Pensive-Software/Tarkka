//! The conflict screen's mocks, on the dotfiles sample: merging its work-setup branch stops on two
//! conflicts in one file, one in another, and a file work-setup deleted. Rebasing it stops on one
//! file at a time.

use std::{path::Path, time::Duration};

use components::Answer;
use gpui::{AnyView, App, Context, Entity, Focusable, Subscription, Window, div, prelude::*};
use mock::Mock;
use model::{
    ConflictSide, GitBackend as _, LeftBy, Projects, Trust,
    fixtures::{self, DOTFILES, DOTFILES_ROOT, FakeGit},
};
use settings::Scope;
use theme::{ActiveTheme, Theme};

use super::{ConflictScreen, file::ConflictFile};
use crate::{
    changed_files::FileLayout,
    editor::ACCEPTS_ONE,
    mock_window,
    project::{ProjectView, mocks::framed_on},
    root::Tarkka,
};

impl ConflictScreen {
    fn answer(&self, conflict: usize, side: ConflictSide, answer: Answer, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor() {
            editor.update(cx, |editor, cx| {
                editor.answer(conflict, side, Some(answer), cx);
                editor.land_lines();
            });
        }
    }

    fn type_in_result(
        &mut self,
        conflict: usize,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.editor().cloned() {
            window.focus(&editor.focus_handle(cx), cx);
            editor.update(cx, |editor, cx| editor.type_in_result(conflict, text, cx));
        }
    }

    /// Accepts both sides of every conflict, and deletes the file that theirs deletes.
    fn settle_all(&mut self, cx: &mut Context<Self>) {
        self.settle_to(&[ConflictSide::Theirs, ConflictSide::Ours], cx)
    }

    /// Accepts only `sides` of every conflict, and only the first of them in the file that theirs
    /// deletes.
    fn settle_to(&mut self, sides: &[ConflictSide], cx: &mut Context<Self>) {
        let editors: Vec<_> = (self.round.files.iter())
            .filter_map(|file| Some((file.path.clone(), file.text()?.editor.clone())))
            .collect();
        for (path, editor) in editors {
            let deleted = path.ends_with(".wezterm.lua");
            editor.update(cx, |editor, cx| {
                for conflict in 0..editor.answered_conflicts().len() {
                    for side in [ConflictSide::Theirs, ConflictSide::Ours] {
                        let answer = match sides.contains(&side) {
                            true if !deleted || side == sides[0] => Answer::Accepted,
                            _ => Answer::Dismissed,
                        };
                        editor.answer(conflict, side, Some(answer), cx);
                    }
                }
                editor.land_lines();
            });
        }
    }
}

pub(in crate::project) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::website("conflicts", |window, cx| {
            cx.new(|cx| Replayed::new(window, cx)).into()
        }),
        // KEEP: the demo people are shown, played by hand from the pull to the merge commit. It
        // earns its place by working, not by its picture, so a mock audit doesn't apply to it.
        // `cargo demo -- --mock conflict_screen/working_demo` starts on it.
        mock_window::mock("conflict_screen", "working_demo", |window, cx| {
            let projects = fixtures::conflicting_pull_projects(cx);
            mock_window::tarkka_on(projects, Some(DOTFILES), window, cx).into()
        }),
        mock_window::mock("conflict_screen", "opened", |window, cx| {
            on_screen(".gitconfig", |_, _, _| {}, window, cx)
        }),
        // Two files called init.lua say which folder each is in.
        mock_window::mock("conflict_screen", "files_flat", |window, cx| {
            in_folders(FileLayout::Flat, window, cx)
        }),
        mock_window::mock("conflict_screen", "files_as_a_tree", |window, cx| {
            in_folders(FileLayout::Tree, window, cx)
        }),
        // The first conflict answered with theirs, the next one waiting for ours.
        mock_window::mock("conflict_screen", "partway", |window, cx| {
            let answer = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
                screen.answer(0, ConflictSide::Ours, Answer::Dismissed, cx);
                screen.answer(1, ConflictSide::Theirs, Answer::Accepted, cx);
            };
            on_screen(".gitconfig", answer, window, cx)
        }),
        // Text of the user's own in the first conflict's result, which answers neither side. While
        // the result has the keyboard, the steps' keys are closed up.
        mock_window::mock("conflict_screen", "typing_a_result", |window, cx| {
            let typing = |screen: &mut ConflictScreen, window: &mut Window, cx: &mut Context<_>| {
                screen.type_in_result(0, "    email = sam@doe.example", window, cx);
            };
            on_screen(".gitconfig", typing, window, cx)
        }),
        // One click settled the first conflict, and theirs keeps its arrow to go in too.
        mock_window::mock("conflict_screen", "accepting_settles", |window, cx| {
            let answer = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                ACCEPTS_ONE.set(true, cx);
                screen.answer(0, ConflictSide::Ours, Answer::Accepted, cx);
            };
            on_screen(".gitconfig", answer, window, cx)
        }),
        // Its last answer settles the file, which marks the step to the next one.
        mock_window::mock("conflict_screen", "settled_light", |window, cx| {
            cx.set_global(Theme::tarkka_light());
            let answer = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
                screen.answer(0, ConflictSide::Ours, Answer::Accepted, cx);
            };
            on_screen(".tmux.conf", answer, window, cx)
        }),
        mock_window::mock("conflict_screen", "deleted_on_theirs", |window, cx| {
            on_screen(".wezterm.lua", |_, _, _| {}, window, cx)
        }),
        mock_window::mock("conflict_screen", "deletes_the_file", |window, cx| {
            let answer = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
            };
            on_screen(".wezterm.lua", answer, window, cx)
        }),
        mock_window::mock("conflict_screen", "keeps_the_file", |window, cx| {
            let answer = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                screen.answer(0, ConflictSide::Ours, Answer::Accepted, cx);
            };
            on_screen(".wezterm.lua", answer, window, cx)
        }),
        // Its conflicts are gone and Git still waits, so it's marked resolved or started over.
        mock_window::mock("conflict_screen", "put_right_elsewhere", |window, cx| {
            let fix = |git: &FakeGit, root: &Path| write_tmux_conf(git, root, "", "");
            after_outside(".tmux.conf", fix, window, cx)
        }),
        // The step went to the first of the markers.
        mock_window::mock("conflict_screen", "markers_left_behind", |window, cx| {
            after_outside(".tmux.conf", leave_markers, window, cx)
        }),
        mock_window::mock("conflict_screen", "markers_asked_about", |window, cx| {
            let projects = fixtures::merging_projects_after(leave_markers, cx);
            let ask = |screen: &mut ConflictScreen, _: &mut Window, _: &mut Context<_>| {
                screen.round.leaving_markers = Some(2);
            };
            screen_of(projects, ".tmux.conf", ask, window, cx)
        }),
        // Settled before the screen opened, so there's no answer to take back.
        mock_window::mock("conflict_screen", "settled_earlier", |window, cx| {
            let settle = |git: &FakeGit, root: &Path| {
                write_tmux_conf(git, root, "", "");
                git.set_staged(root, Trust::Trusted, &[".tmux.conf".into()], true)
                    .expect("it's a sample");
            };
            after_outside(".tmux.conf", settle, window, cx)
        }),
        mock_window::mock("conflict_screen", "not_on_disk", |window, cx| {
            let lose = |git: &FakeGit, root: &Path| git.lose_file(root, ".tmux.conf");
            after_outside(".tmux.conf", lose, window, cx)
        }),
        // Three panes don't fit, so each side goes over the other, under the line to type on.
        mock_window::mock("conflict_screen", "narrow", |window, cx| {
            on_screen(".gitconfig", |_, _, _| {}, window, cx)
        })
        .size(900., 700.),
        mock_window::mock(
            "conflict_screen",
            "narrow_deleted_on_theirs",
            |window, cx| on_screen(".wezterm.lua", |_, _, _| {}, window, cx),
        )
        .size(900., 700.),
        // A picture has no lines to take, so one side's stays whole.
        mock_window::mock("conflict_screen", "picture", |window, cx| {
            on_icon(|_, _| {}, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("conflict_screen", "picture_taken", |window, cx| {
            on_icon(|_, _| {}, take_theirs, window, cx)
        }),
        // Someone made their own out of the two, which Mark resolved keeps.
        mock_window::mock("conflict_screen", "picture_of_their_own", |window, cx| {
            let own = |git: &FakeGit, root: &Path| {
                let icon = fixtures::icon();
                let own = icon.base.bytes().expect("it's a picture");
                git.write_file(root, &icon.path, own)
                    .expect("it's a sample");
            };
            on_icon(own, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("conflict_screen", "narrow_picture", |window, cx| {
            on_icon(|_, _| {}, take_theirs, window, cx)
        })
        .size(720., 800.),
        // Every file settled, so the last step commits the merge.
        mock_window::mock("conflict_screen", "ready_to_commit", |window, cx| {
            on_screen(
                ".gitconfig",
                |screen, _, cx| screen.settle_all(cx),
                window,
                cx,
            )
        }),
        mock_window::mock("conflict_screen", "abort_armed", |window, cx| {
            let arm = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
                screen.arm_abort(cx);
            };
            on_screen(".gitconfig", arm, window, cx)
        }),
        mock_window::mock("conflict_screen", "rebase", |window, cx| {
            let rebasing = fixtures::rebasing_work_setup_projects(|_, _| {}, cx);
            screen_of(rebasing, ".gitconfig", |_, _, _| {}, window, cx)
        }),
        mock_window::mock("conflict_screen", "restoring_a_stash", |window, cx| {
            restoring(|_, _, _| {}, window, cx)
        }),
        mock_window::mock("conflict_screen", "stash_ready_to_finish", |window, cx| {
            restoring(|screen, _, cx| screen.settle_all(cx), window, cx)
        }),
        mock_window::mock("conflict_screen", "cherry_picking", |window, cx| {
            let projects = fixtures::cherry_picking_projects(|_, _| {}, cx);
            screen_of(projects, ".gitconfig", |_, _, _| {}, window, cx)
        }),
        mock_window::mock(
            "conflict_screen",
            "cherry_pick_ready_to_commit",
            |window, cx| {
                let projects = fixtures::cherry_picking_projects(|_, _| {}, cx);
                let settle = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                    screen.settle_all(cx)
                };
                screen_of(projects, ".gitconfig", settle, window, cx)
            },
        ),
        mock_window::mock(
            "conflict_screen",
            "cherry_pick_of_nothing_with_more",
            |window, cx| {
                let projects = fixtures::picking_two_projects(|_, _| {}, cx);
                let settle = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                    screen.settle_to(&[ConflictSide::Ours], cx)
                };
                screen_of(projects, "tmux.conf", settle, window, cx)
            },
        ),
        // The first commit settled and made again, the second made without stopping, and the last
        // one settled, so the last step finishes the rebase.
        mock_window::mock("conflict_screen", "rebase_ready_to_finish", |window, cx| {
            let go_on = |git: &FakeGit, root: &Path| {
                let (trusted, theirs) = (Trust::Trusted, ConflictSide::Theirs);
                git.take_side(root, trusted, Path::new(".gitconfig"), theirs)
                    .and_then(|()| git.continue_rebase(root, trusted))
                    .expect("it's a sample");
            };
            let rebasing = fixtures::rebasing_work_setup_projects(go_on, cx);
            let settle = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
                screen.settle_all(cx)
            };
            screen_of(rebasing, ".tmux.conf", settle, window, cx)
        }),
    ]
}

/// The screen alone, with nowhere to go back to. Once the merge is committed it starts over.
struct Replayed {
    tarkka: Entity<Tarkka>,
    screen: Entity<ConflictScreen>,
    _following: Subscription,
}

/// Long enough to see that it was committed.
const REPLAY_AFTER: Duration = Duration::from_millis(1500);

impl Replayed {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tarkka = on_screen(".gitconfig", |_, _, _| {}, window, cx);
        let tarkka = tarkka.downcast::<Tarkka>().expect("it is one");
        let view = (tarkka.read(cx).project_view()).expect("it shows a project");
        let view = view.clone();
        let screen = view.read(cx).conflict_screen().expect("Git stopped");
        Self {
            screen: screen.clone(),
            _following: cx.observe_in(&view, window, Self::stay),
            tarkka,
        }
    }

    fn stay(&mut self, view: Entity<ProjectView>, window: &mut Window, cx: &mut Context<Self>) {
        if view.read(cx).conflict_screen().is_some() {
            return;
        }
        let path = self.screen.read(cx).shown_path().map(Path::to_path_buf);
        let stopped = self
            .screen
            .read(cx)
            .worktree
            .changes(cx)
            .in_progress
            .is_some();
        if stopped {
            view.update(cx, |view, cx| view.resolve_conflicts(path, window, cx));
            return window.focus(&self.screen.focus_handle(cx), cx);
        }
        self._following = Subscription::new(|| {});
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REPLAY_AFTER).await;
            this.update_in(cx, |this, window, cx| {
                *this = Self::new(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Replayed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The window commits the merge, so it stays for as long.
        let _ = &self.tarkka;
        let theme = cx.theme();
        div()
            .flex()
            .size_full()
            .bg(theme.colors.surface_app)
            .text_color(theme.colors.text)
            .font_family(theme.fonts.ui.clone())
            .child(self.screen.clone())
    }
}

/// Settles tmux's conflict but for two of its marker lines.
fn leave_markers(git: &FakeGit, root: &Path) {
    write_tmux_conf(git, root, "=======\n", ">>>>>>> work-setup\n")
}

/// Settles .tmux.conf by hand, with both sides in it.
fn write_tmux_conf(git: &FakeGit, root: &Path, between: &str, after: &str) {
    let text = format!(
        "# Number windows from 1, like the keyboard.\nset -g base-index 1\nset -g mouse on\n\
         {between}set -g history-limit 50000\n{after}bind r source-file ~/.tmux.conf\n"
    );
    git.write_file(root, Path::new(".tmux.conf"), text.as_bytes())
        .expect("it's a sample");
}

fn on_screen(
    path: &'static str,
    then: fn(&mut ConflictScreen, &mut Window, &mut Context<ConflictScreen>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    screen_of(fixtures::merging_projects(cx), path, then, window, cx)
}

/// Does `outside` first, as another program would.
fn after_outside(
    path: &'static str,
    outside: fn(&FakeGit, &Path),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let projects = fixtures::merging_projects_after(outside, cx);
    screen_of(projects, path, |_, _, _| {}, window, cx)
}

/// The same conflicts, left by a stash.
fn restoring(
    then: fn(&mut ConflictScreen, &mut Window, &mut Context<ConflictScreen>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let popped = |git: &FakeGit, root: &Path| git.leave_only_conflicts(root, LeftBy::Stash);
    let mut projects = fixtures::merging_projects_after(popped, cx);
    projects.show_popped(Path::new(DOTFILES_ROOT), "57a5", cx);
    screen_of(projects, ".gitconfig", then, window, cx)
}

fn on_icon(
    outside: fn(&FakeGit, &Path),
    then: fn(&mut ConflictScreen, &mut Window, &mut Context<ConflictScreen>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let projects = fixtures::merging_more_projects(vec![fixtures::icon()], outside, cx);
    screen_of(projects, "icon.png", then, window, cx)
}

/// Stopped on files in folders too, the first conflict of one of them answered.
fn in_folders(layout: FileLayout, window: &mut Window, cx: &mut App) -> AnyView {
    let projects = fixtures::merging_more_projects(fixtures::in_folders(), |_, _| {}, cx);
    let answer = |screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<_>| {
        screen.answer(0, ConflictSide::Theirs, Answer::Accepted, cx);
        screen.answer(0, ConflictSide::Ours, Answer::Dismissed, cx);
    };
    let view = screen_of(projects, ".config/nvim/init.lua", answer, window, cx);
    // Opening the window reset the settings.
    layout.show_in(Scope::Everywhere, cx);
    view
}

fn take_theirs(screen: &mut ConflictScreen, _: &mut Window, cx: &mut Context<ConflictScreen>) {
    let accepted = Some(Answer::Accepted);
    screen.answer_binary(Path::new("icon.png"), ConflictSide::Theirs, accepted, cx);
}

fn screen_of(
    projects: Projects,
    path: &'static str,
    then: fn(&mut ConflictScreen, &mut Window, &mut Context<ConflictScreen>),
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let setup = move |view: &mut ProjectView, window: &mut Window, cx: &mut Context<_>| {
        view.resolve_conflicts(Some(path.into()), window, cx);
        let screen = view.conflict_screen().expect("Git stopped").clone();
        let mut done = false;
        cx.observe_in(&screen, window, move |_, screen, window, cx| {
            let read = screen
                .read(cx)
                .round
                .files
                .iter()
                .all(ConflictFile::is_read);
            if read && !done {
                done = true;
                screen.update(cx, |screen, cx| then(screen, window, cx));
            }
        })
        .detach();
    };
    framed_on(projects, DOTFILES, setup, window, cx)
}
