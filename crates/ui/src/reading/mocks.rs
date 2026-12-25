//! The reading view's mocks, on invented pull requests. Sending a comment only shows it as sent.

use components::after_layout;
use gpui::{AnyView, App, AppContext, Context, Entity, Focusable, Pixels, Window};
use mock::Mock;
use model::{
    ReviewThread,
    fixtures::{
        self,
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
use crate::{changed_files::FileLayout, mock_window};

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
    crate::declare_settings(cx);
    FileLayout::Tree.show_in(Scope::Everywhere, cx);
    let projects = cx.new(|_| fixtures::clean_projects());
    let view = cx.new(|cx| ReadingView::new(subject, read, threads, projects, cx));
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
    }
}

fn everyday(then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    let read = reading::everyday(cx);
    let threads = reading::everyday_threads(&read, cx);
    let subject = pull_request(418, "Hold boats for late trains");
    open(subject, files(read), threads, then, window, cx)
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
                    let file = view.current_file();
                    view.reveal(file + 2, 0..400, cx);
                    view.go_to_file(file + 2, window, cx);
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
        mock_window::fixed("reading", "comments_by", |window, cx| {
            everyday(|view, _, cx| view.open_comments_by("jonas", cx), window, cx)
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
