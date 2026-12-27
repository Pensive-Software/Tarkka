//! The reading view's mocks, on invented pull requests. Sending a comment only shows it as sent.

use std::{future, rc::Rc, sync::Arc, time::Duration};

use anyhow::Result;
use components::after_layout;
use gpui::{AnyView, App, AppContext, Context, Entity, Focusable, Pixels, Task, Window};
use mock::Mock;
use model::{
    CheckState, ForgeProblem, FullPullRequest, ReviewThread, Verdict,
    fixtures::{
        self, FakeGit, RefusedWrite,
        reading::{self, ChangedFile},
    },
};
use settings::Scope;
use theme::DensityPreset;

use super::{
    AddComment, FindFile, PickMoreDown, ReadFile, ReadingView, SendComments, ShowKeys, StepBack,
    StepForward, Subject, WriteComment,
    comments::{CommentId, Status},
    lines::RowKind,
    loading::Loading,
    retry::Retry,
};
use crate::{changed_files::FileLayout, mock_window, sign_in::SignIn};

fn files(files: Vec<ChangedFile>) -> Vec<ReadFile> {
    files
        .into_iter()
        .map(|file| ReadFile {
            change: file.change,
            document: Some(file.document),
            failed: None,
        })
        .collect()
}

/// Runs once the page is laid out.
type Then = fn(&mut ReadingView, &mut Window, &mut Context<ReadingView>);

impl ReadingView {
    /// Skips the wait that comes before the spinner.
    pub(crate) fn show_spinner(&mut self, cx: &mut Context<Self>) {
        self.loading = Loading::Slow;
        cx.notify();
    }

    /// Looks as if reading the files again is slow enough for a spinner.
    pub(crate) fn show_trying_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then: Then = |view, _, cx| {
            view.retry = Retry::Slow;
            cx.notify();
        };
        once_laid_out(cx.entity(), then, window);
    }

    /// Leaves the comment half-written, on the first two changed lines.
    pub(crate) fn show_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then: Then = |view, window, cx| {
            comment(view, 1, "Keep these in one place.", window, cx);
        };
        once_laid_out(cx.entity(), then, window);
    }

    pub(crate) fn show_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then: Then = |view, window, cx| {
            comment(view, 0, "Keep these in one place.", window, cx);
            view.add_comment(&AddComment, window, cx);
        };
        once_laid_out(cx.entity(), then, window);
    }

    pub(crate) fn open_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then: Then = |view, window, cx| view.show_keys(&ShowKeys, window, cx);
        once_laid_out(cx.entity(), then, window);
    }

    pub(crate) fn show_dropped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then: Then = |view, window, cx| {
            comment(view, 0, "Keep these in one place.", window, cx);
            view.add_comment(&AddComment, window, cx);
            comment(view, 1, "This one can wait.", window, cx);
            view.add_comment(&AddComment, window, cx);
            if let Some(id) = view.comments.unsent().last().map(|comment| comment.id) {
                view.delete_comment(id, cx);
            }
        };
        once_laid_out(cx.entity(), then, window);
    }

    pub(crate) fn show_own_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then: Then = |view, window, cx| {
            step(view, 1, window, cx);
            comment(view, 1, "Keep these in one place.", window, cx);
            view.add_comment(&AddComment, window, cx);
            view.open_comments(Status::Unsent, cx);
            step(view, 1, window, cx);
        };
        once_laid_out(cx.entity(), then, window);
    }
}

fn open(
    subject: Subject,
    read: Vec<ReadFile>,
    threads: Vec<ReviewThread>,
    then: Then,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let projects = cx.new(|_| fixtures::clean_projects());
    let build = |cx: &mut Context<_>| ReadingView::new(subject, read, threads, projects, cx);
    show(build, then, window, cx)
}

fn show(
    build: impl FnOnce(&mut Context<ReadingView>) -> ReadingView,
    then: Then,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    crate::declare_settings(cx);
    FileLayout::Tree.show_in(Scope::Everywhere, cx);
    let view = cx.new(build);
    let sending = view.downgrade();
    cx.subscribe(&view, move |_, SendComments(ids), cx| {
        sending
            .update(cx, |view, cx| view.comments_sent(ids, cx))
            .ok();
    })
    .detach();
    window.focus(&view.focus_handle(cx), cx);
    once_laid_out(view.clone(), then, window);
    view.into()
}

fn once_laid_out(view: Entity<ReadingView>, then: Then, window: &Window) {
    after_layout(window, move |window, cx| {
        if view.read(cx).scroll_ready() {
            view.update(cx, |view, cx| then(view, window, cx));
        } else {
            once_laid_out(view, then, window);
        }
    });
}

fn pull_request(number: usize, title: &str) -> Subject {
    Subject::PullRequest {
        number,
        title: title.into(),
        source: None,
    }
}

fn everyday(then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    let read = reading::everyday(cx);
    let threads = reading::everyday_threads(&read, cx);
    let subject = pull_request(418, "Hold boats for late trains");
    open(subject, files(read), threads, then, window, cx)
}

/// Two of its checks failed and one is still running.
fn fail_checks(full: &mut FullPullRequest) {
    let ended = [
        ("test (windows)", CheckState::Failed, 252),
        ("mocks", CheckState::Failed, 110),
        ("test (linux)", CheckState::Running, 180),
    ];
    for (check, (name, state, lasted)) in full.checks.iter_mut().zip(ended) {
        let now = fixtures::as_of();
        check.name = name.into();
        check.state = state;
        check.started = Some(now - Duration::from_secs(lasted));
        check.ended = (state == CheckState::Failed).then_some(now);
    }
}

/// Everyone went on until it was approved.
fn talk_long(full: &mut FullPullRequest) {
    let approved = Some(Verdict::Approved);
    let more = [
        (
            "ragna",
            None,
            58,
            "Pushed that. `read_hold` takes the whole line now.",
        ),
        (
            "kaito",
            None,
            55,
            "The night crew asked if a hold can be ended by hand. Not for this one, but the button would go beside the time.",
        ),
        ("ragna", None, 52, "Good idea, noted in #421."),
        (
            "coverage-bot",
            None,
            50,
            "Coverage went from 82.0% to 82.3%, with 5 files changed.",
        ),
        (
            "wanda",
            None,
            44,
            "Freight sails by weight, not by the clock. Does a hold move a lorry to the next boat?",
        ),
        (
            "ragna",
            None,
            40,
            "No, a lorry keeps its place. This is the test for it:\n\n```rust\nassert_eq!(hold.lorries(), before);\n```",
        ),
        (
            "mira",
            approved,
            31,
            "Reads well now. The words on the screens are clear too.",
        ),
        ("jonas", approved, 12, ""),
    ];
    let more = more.map(|(who, verdict, age, text)| reading::remark(who, verdict, age, text));
    full.remarks.extend(more);
    for review in &mut full.pull.reviews {
        review.verdict = Verdict::Approved;
    }
}

fn open_line_comment(view: &mut ReadingView, _: &mut Window, cx: &mut Context<ReadingView>) {
    view.toggle_line_comment((0, 0), cx);
    view.toggle_resolved(0, cx);
}

/// Some of its comments on the code are resolved.
fn line_comment(window: &mut Window, cx: &mut App) -> AnyView {
    let resolve_some = |full: &mut FullPullRequest| {
        for thread in &mut full.threads[4..=6] {
            thread.resolved = true;
        }
    };
    from_git(
        FakeGit::default(),
        resolve_some,
        open_line_comment,
        window,
        cx,
    )
}

/// The everyday one, `with` something about it changed, read from `git`.
fn from_git(
    git: FakeGit,
    with: fn(&mut FullPullRequest),
    then: Then,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let answer = move |mut full: FullPullRequest, _: &mut App| {
        with(&mut full);
        Task::ready(Ok(full))
    };
    asked(git, answer, then, window, cx)
}

/// The everyday one, while its forge gives `answer`.
fn asked(
    git: FakeGit,
    answer: impl Fn(FullPullRequest, &mut App) -> Task<Result<FullPullRequest>> + 'static,
    then: Then,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let git = Arc::new(git);
    let (full, repository) = reading::everyday_pull_request(&git, cx);
    let projects = cx.new(|_| {
        let mut projects = fixtures::trusting(git);
        projects.as_of = Some(fixtures::as_of());
        projects
    });
    let worktree = fixtures::TARKKA_ROOT.into();
    let pull = full.pull.clone();
    let ask = move |cx: &mut App| answer(full.clone(), cx);
    let sign_in = cx.new(|_| SignIn::new(Rc::new(|_, _, _| {})));
    let build = |cx: &mut Context<_>| {
        let mut view =
            ReadingView::pull_request(pull, ask, repository, worktree, projects, sign_in, cx);
        view.came_from("All open".into(), cx);
        view
    };
    show(build, then, window, cx)
}

/// Its forge hasn't answered yet, and it's slow enough for a spinner.
fn opening(window: &mut Window, cx: &mut App) -> Entity<ReadingView> {
    let never = |_, cx: &mut App| cx.background_spawn(future::pending());
    let view = asked(FakeGit::default(), never, |_, _, _| {}, window, cx);
    let view = view.downcast::<ReadingView>().expect("it is one");
    view.update(cx, |view, cx| view.show_spinner(cx));
    view
}

fn sweeping(then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    let read = reading::sweeping(cx);
    let threads = reading::sweeping_threads(&read, cx);
    let subject = pull_request(431, "Give every pier its own type");
    open(subject, files(read), threads, then, window, cx)
}

/// Goes on as many lines as `more` says past the picked one.
fn comment(
    view: &mut ReadingView,
    more: usize,
    text: &'static str,
    window: &mut Window,
    cx: &mut Context<ReadingView>,
) {
    for _ in 0..more {
        view.pick_more_down(&PickMoreDown, window, cx);
    }
    view.write_comment(&WriteComment, window, cx);
    view.type_comment(text, cx);
}

fn step(view: &mut ReadingView, times: usize, window: &mut Window, cx: &mut Context<ReadingView>) {
    for _ in 0..times {
        view.step_forward(&StepForward, window, cx);
    }
}

/// Brings the first of them near the top of the page.
fn open_threads(view: &mut ReadingView, ids: &[CommentId], cx: &mut Context<ReadingView>) {
    for &id in ids {
        view.toggle_thread(id, cx);
    }
    let first = RowKind::Comment(ids[0]);
    let row = view.lines.rows.iter().position(|row| row.kind == first);
    view.held = row.map(|row| (row - 3, Pixels::ZERO));
    view.pinned = false;
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::mock("reading", "everyday", |window, cx| {
            everyday(|_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "pull_request", |window, cx| {
            from_git(FakeGit::default(), |_| {}, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "pull_request_checks_failed", |window, cx| {
            from_git(FakeGit::default(), fail_checks, |_, _, _| {}, window, cx)
        }),
        // Everyone went on until it was approved.
        mock_window::fixed("reading", "pull_request_talk", |window, cx| {
            from_git(FakeGit::default(), talk_long, |_, _, _| {}, window, cx)
        })
        .size(1100., 800.),
        // A line comment and the resolved ones open.
        mock_window::fixed("reading", "pull_request_line_comment", line_comment).size(1100., 1400.),
        // As wide as in the smallest window.
        mock_window::fixed("reading", "pull_request_line_comment_narrow", line_comment)
            .size(720., 1700.),
        // Everything besides the reviews.
        mock_window::fixed("reading", "pull_request_others", |window, cx| {
            let then: Then = |view, _, cx| view.toggle_others(cx);
            from_git(FakeGit::default(), talk_long, then, window, cx)
        })
        .size(1100., 1400.),
        // Comments and no review yet, too long for the page.
        mock_window::fixed("reading", "pull_request_unreviewed", |window, cx| {
            let unreviewed = |full: &mut FullPullRequest| {
                talk_long(full);
                full.pull.reviews.clear();
                full.threads.clear();
                full.remarks.retain(|remark| remark.verdict.is_none());
            };
            from_git(FakeGit::default(), unreviewed, |_, _, _| {}, window, cx)
        })
        .size(1100., 800.),
        // Its files are slow enough to come for a spinner.
        mock_window::fixed("reading", "pull_request_reading", |window, cx| {
            let view = opening(window, cx);
            let (full, _) = reading::everyday_pull_request(&FakeGit::default(), cx);
            view.update(cx, |view, cx| {
                view.reader = None;
                view.opened(full, cx);
            });
            view.into()
        }),
        mock_window::mock("reading", "pull_request_opening", |window, cx| {
            opening(window, cx).into()
        }),
        mock_window::mock("reading", "pull_request_unopened", |window, cx| {
            let offline = |_, _: &mut App| Task::ready(Err(ForgeProblem::Offline.into()));
            asked(FakeGit::default(), offline, |_, _, _| {}, window, cx)
        }),
        // Down to where the first file starts.
        mock_window::fixed("reading", "pull_request_files", |window, cx| {
            from_git(
                FakeGit::default(),
                |_| {},
                |view, window, cx| step(view, 1, window, cx),
                window,
                cx,
            )
        }),
        // On the file that has a comment on all of it.
        mock_window::mock("reading", "pull_request_file_comment", |window, cx| {
            from_git(
                FakeGit::default(),
                |_| {},
                |view, window, cx| view.go_to_file(3, window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("reading", "pull_request_comments", |window, cx| {
            from_git(
                FakeGit::default(),
                |_| {},
                |view, _, cx| view.open_comments(Status::OnForge, cx),
                window,
                cx,
            )
        }),
        // Nothing sends them yet, so they can only be copied.
        mock_window::mock("reading", "pull_request_unsent", |window, cx| {
            from_git(
                FakeGit::default(),
                |_| {},
                |view, window, cx| {
                    step(view, 1, window, cx);
                    comment(view, 1, "Say which berth this is.", window, cx);
                    view.add_comment(&AddComment, window, cx);
                    view.open_comments(Status::Unsent, cx);
                },
                window,
                cx,
            )
        }),
        // Long names in the smallest window, and nothing written.
        mock_window::fixed("reading", "pull_request_bare", |window, cx| {
            let bare = |full: &mut FullPullRequest| {
                full.description.clear();
                full.remarks.clear();
                full.threads.clear();
                full.pull.reviews.clear();
                full.waiting_on.clear();
                full.pull.wants_you = false;
                full.pull.title =
                    "Hold boats for late trains, and say on every pier how long they wait".into();
                full.pull.head = "ragna/hold-boats-for-late-trains-and-say-so-on-every-pier".into();
            };
            let then: Then = |view, _, cx| {
                view.came_from("Ready for kiosks, from a harbor, under 50 lines".into(), cx);
            };
            from_git(FakeGit::default(), bare, then, window, cx)
        })
        .size(720., 480.),
        mock_window::mock("reading", "pull_request_failed", |window, cx| {
            let git = FakeGit::default();
            git.refuse_writes(Some(RefusedWrite::PullRequest));
            from_git(git, |_| {}, |_, _, _| {}, window, cx)
        }),
        // Partway, with the highlight on the one that's deleted.
        mock_window::mock("reading", "partway", |window, cx| {
            everyday(|view, window, cx| step(view, 17, window, cx), window, cx)
        }),
        mock_window::mock("reading", "sweeping", |window, cx| {
            sweeping(
                |view, window, cx| {
                    view.go_to_file(214, window, cx);
                    step(view, 2, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::mock("reading", "files_flat", |window, cx| {
            let view = everyday(|view, window, cx| step(view, 17, window, cx), window, cx);
            FileLayout::Flat.show_in(Scope::Everywhere, cx);
            view
        }),
        mock_window::fixed("reading", "keys", |window, cx| {
            everyday(
                |view, window, cx| {
                    step(view, 3, window, cx);
                    view.step_back(&StepBack, window, cx);
                    view.show_keys(&ShowKeys, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "find", |window, cx| {
            sweeping(
                |view, window, cx| {
                    view.find_file(&FindFile, window, cx);
                    let find = view.find.clone();
                    find.update(cx, |find, cx| find.set_text("tide state", cx));
                    view.pick(1, cx);
                },
                window,
                cx,
            )
        }),
        // Every line of the first file's folds shown, where the editor would open them.
        mock_window::fixed("reading", "folds_open", |window, cx| {
            everyday(
                |view, window, cx| {
                    view.reveal(2, 0..400, cx);
                    view.go_to_file(2, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            everyday(|view, window, cx| step(view, 16, window, cx), window, cx)
        }),
        mock_window::fixed("reading", "empty", |window, cx| {
            open(
                pull_request(420, "Tidy up"),
                Vec::new(),
                Vec::new(),
                |_, _, _| {},
                window,
                cx,
            )
        }),
        // Removed, added and unchanged lines picked together, down to a fold.
        mock_window::fixed("reading", "picked", |window, cx| {
            everyday(
                |view, window, cx| {
                    step(view, 2, window, cx);
                    for _ in 0..6 {
                        view.pick_more_down(&PickMoreDown, window, cx);
                    }
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "writing", |window, cx| {
            everyday(
                |view, window, cx| {
                    step(view, 5, window, cx);
                    let text =
                        "Could the pier be named here too?\nIt's the first thing people ask.";
                    comment(view, 2, text, window, cx);
                },
                window,
                cx,
            )
        }),
        // One given up on, over one deleted.
        mock_window::mock("reading", "dropped", |window, cx| {
            everyday(
                |view, window, cx| {
                    step(view, 5, window, cx);
                    comment(view, 1, "Say which train here.", window, cx);
                    view.cancel_writing(window, cx);
                    comment(view, 0, "This one can wait.", window, cx);
                    view.add_comment(&AddComment, window, cx);
                    let id = view.comments.unsent().next().unwrap().id;
                    view.delete_comment(id, cx);
                },
                window,
                cx,
            )
        }),
        // Your own comment among others', one of them open.
        mock_window::fixed("reading", "threads", |window, cx| {
            everyday(
                |view, window, cx| {
                    view.toggle_thread(0, cx);
                    step(view, 5, window, cx);
                    comment(view, 1, "Say which train here.", window, cx);
                    view.add_comment(&AddComment, window, cx);
                },
                window,
                cx,
            )
        }),
        // A suggested change, a block of code and a list, each in an open comment.
        mock_window::fixed("reading", "formatted", |window, cx| {
            everyday(|view, _, cx| open_threads(view, &[3, 1, 4], cx), window, cx)
        }),
        mock_window::fixed("reading", "formatted_dense", |window, cx| {
            cx.set_global(DensityPreset::Dense.density());
            everyday(|view, _, cx| open_threads(view, &[3, 1, 4], cx), window, cx)
        }),
        mock_window::fixed("reading", "long_comment", |window, cx| {
            everyday(|view, _, cx| open_threads(view, &[6], cx), window, cx)
        }),
        mock_window::mock("reading", "comments", |window, cx| {
            everyday(
                |view, window, cx| {
                    view.open_comments(Status::OnForge, cx);
                    step(view, 1, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "comments_resolved", |window, cx| {
            everyday(
                |view, window, cx| {
                    view.open_comments(Status::OnForge, cx);
                    view.show_resolved(cx);
                    step(view, 10, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "comments_unsent", |window, cx| {
            everyday(
                |view, window, cx| {
                    step(view, 1, window, cx);
                    comment(view, 0, "This one can wait.", window, cx);
                    view.add_comment(&AddComment, window, cx);
                    step(view, 4, window, cx);
                    comment(view, 7, "Could the pier be named here too?", window, cx);
                    view.add_comment(&AddComment, window, cx);
                    view.open_comments(Status::Unsent, cx);
                    step(view, 2, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "comments_prompt", |window, cx| {
            everyday(
                |view, _, cx| {
                    view.open_comments(Status::OnForge, cx);
                    view.show_prompt(cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "comments_none", |window, cx| {
            let subject = Subject::Commit {
                sha: "a81be07".into(),
                title: "Hold boats for late trains".into(),
            };
            let read = files(reading::everyday(cx));
            let then: Then = |view, _, cx| view.open_comments(Status::Unsent, cx);
            open(subject, read, Vec::new(), then, window, cx)
        }),
        mock_window::fixed("reading", "comments_uncommitted", |window, cx| {
            let read = files(reading::everyday(cx));
            let then: Then = |view, window, cx| {
                step(view, 3, window, cx);
                comment(view, 2, "Keep these in one place.", window, cx);
                view.add_comment(&AddComment, window, cx);
                view.open_comments(Status::Unsent, cx);
            };
            open(Subject::Uncommitted, read, Vec::new(), then, window, cx)
        }),
        mock_window::fixed("reading", "comments_files_gone", |window, cx| {
            let read = files(reading::everyday(cx));
            let then: Then = |view, window, cx| {
                step(view, 3, window, cx);
                comment(view, 2, "Keep these in one place.", window, cx);
                view.add_comment(&AddComment, window, cx);
                view.set_files(Vec::new(), cx);
                view.open_comments(Status::Unsent, cx);
            };
            open(Subject::Uncommitted, read, Vec::new(), then, window, cx)
        }),
        mock_window::fixed("reading", "dropped_files_gone", |window, cx| {
            let read = files(reading::everyday(cx));
            let then: Then = |view, window, cx| {
                step(view, 3, window, cx);
                comment(view, 0, "Keep these in one place.", window, cx);
                view.add_comment(&AddComment, window, cx);
                view.set_files(Vec::new(), cx);
                let id = view.comments.unsent().next().unwrap().id;
                view.delete_comment(id, cx);
            };
            open(Subject::Uncommitted, read, Vec::new(), then, window, cx)
        })
        .size(960., 540.),
    ]
}
