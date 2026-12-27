use std::{rc::Rc, sync::Arc};

use gpui::{AppContext as _, Entity, Task, TestAppContext, VisualTestContext, size};
use model::{
    DiffLine, ForgeRepository, Projects, ReviewPlace, Rope,
    fixtures::{FakeGit, TARKKA_ROOT, reading, trusting},
};

use super::*;
use crate::{
    reading::tests::settle,
    sign_in::SignIn,
    test_support::{init, px, secondary},
};

/// The projects, in a window that shows a pull request's page.
fn window(cx: &mut TestAppContext) -> (Entity<Projects>, Arc<FakeGit>, &mut VisualTestContext) {
    init(cx);
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| trusting(git.clone()));
    let (_, cx) = cx.add_window_view(|_, cx| page(&projects, &git, cx));
    cx.simulate_resize(size(px(1200.), px(900.)));
    settle(cx);
    (projects, git, cx)
}

fn page(projects: &Entity<Projects>, git: &FakeGit, cx: &mut Context<ReadingView>) -> ReadingView {
    let (full, repository) = reading::everyday_pull_request(git, cx);
    let pull = full.pull.clone();
    let ask = move |_: &mut App| Task::ready(Ok(full.clone()));
    let worktree = TARKKA_ROOT.into();
    let projects = projects.clone();
    let sign_in = cx.new(|_| SignIn::new(Rc::new(|_, _, _| {})));
    ReadingView::pull_request(pull, ask, repository, worktree, projects, sign_in, cx)
}

fn close(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.replace_root(cx, |_, _| gpui::Empty));
    settle(cx);
}

/// Closes the page that shows and opens the pull request again.
fn open_again(
    projects: &Entity<Projects>,
    git: &FakeGit,
    cx: &mut VisualTestContext,
) -> Entity<ReadingView> {
    close(cx);
    let view = cx.update(|window, cx| window.replace_root(cx, |_, cx| page(projects, git, cx)));
    settle(cx);
    view
}

/// What each comment says, where it is and whether it's ticked.
fn unsent(
    view: &Entity<ReadingView>,
    cx: &mut VisualTestContext,
) -> Vec<(String, ReviewPlace, bool)> {
    view.read_with(cx, |view, _| {
        let unsent = view.comments.unsent();
        unsent
            .map(|it| (it.text(), it.thread.place.clone(), it.included))
            .collect()
    })
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    settle(cx);
}

fn on_line(line: usize) -> ReviewPlace {
    let line = DiffLine::New(line);
    ReviewPlace::Lines {
        first: line,
        last: line,
    }
}

#[gpui::test]
fn comments_are_still_there_when_the_pull_request_opens_again(cx: &mut TestAppContext) {
    let (projects, git, cx) = window(cx);
    let view = open_again(&projects, &git, cx);
    view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle, cx));
    press(cx, "space down c");
    cx.simulate_input("Why this version?");
    press(cx, &secondary("enter"));
    view.update(cx, |view, _| {
        let id = view.comments.unsent().next().unwrap().id;
        view.comments.get_mut(id).unwrap().included = false;
    });
    press(cx, "down c");
    cx.simulate_input("Half a thou");
    drop(view);

    let kept = [
        ("Why this version?".to_string(), on_line(2), false),
        ("Half a thou".to_string(), on_line(3), true),
    ];
    let view = open_again(&projects, &git, cx);
    assert_eq!(unsent(&view, cx), kept);
    drop(view);
    close(cx);
    // Closes before its files are there.
    cx.update(|window, cx| {
        window.replace_root(cx, |_, cx| page(&projects, &git, cx));
        window.replace_root(cx, |_, _| gpui::Empty);
    });
    let view = open_again(&projects, &git, cx);
    assert_eq!(unsent(&view, cx), kept);
}

/// Leaves a comment on `line` of the manifest from when its text was `was`.
fn left_on(
    line: usize,
    was: impl Fn(&str) -> String,
    cx: &mut TestAppContext,
) -> Vec<(String, ReviewPlace, bool)> {
    let (projects, git, cx) = window(cx);
    let view = open_again(&projects, &git, cx);
    let (thread, code, repository) = view.read_with(cx, |view, _| {
        let mut files = view.files.iter();
        let file = files.find(|file| file.file.change.path.ends_with("Cargo.toml"));
        let file = file.unwrap();
        let (old, new) = file.texts.clone().unwrap().into_sides();
        let said = vec![model::ReviewComment::local("You", "Why?")];
        let path = file.file.change.path.clone();
        let thread = model::ReviewThread::local(path, on_line(line), said);
        let code = CommentedCode {
            lines: vec![DiffLine::New(line)],
            diff: "+as it was".into(),
            old,
            new: Rope::from_str(&was(&new.to_string())),
        };
        let repository: ForgeRepository = view.reader.as_ref().unwrap().repository.clone();
        (thread, code, repository)
    });
    let comment = UnsentComment {
        thread,
        code: Some(code),
        included: true,
    };
    projects.update(cx, |projects, _| {
        projects.keep_unsent(&repository, 418, [comment])
    });
    drop(view);
    let view = open_again(&projects, &git, cx);
    unsent(&view, cx)
}

#[gpui::test]
fn a_comment_goes_where_a_push_moved_its_line(cx: &mut TestAppContext) {
    let without_first = |text: &str| text.split_once('\n').unwrap().1.to_string();
    let left = left_on(1, without_first, cx);
    assert_eq!(left, [("Why?".to_string(), on_line(2), true)]);
}

#[gpui::test]
fn a_comment_keeps_its_code_when_a_push_changed_its_line(cx: &mut TestAppContext) {
    let left = left_on(2, |text| text.replace("0.9.0", "0.8.9"), cx);
    let was = ReviewPlace::Outdated("+as it was".into());
    assert_eq!(left, [("Why?".to_string(), was, true)]);
}
