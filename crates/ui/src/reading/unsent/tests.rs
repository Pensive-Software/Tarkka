use std::sync::Arc;

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext, size};
use model::{
    DiffLine, LivePullRequest, Projects, PullRequestSummary, ReviewPlace, Rope, TokenSource,
    WriteProblem,
    fixtures::{FakeGit, TARKKA_ROOT, reading, trusting},
};

use super::*;
use crate::{
    reading::tests::settle,
    sign_in::SignIn,
    test_support::{init, px, secondary},
};

/// A window that shows a pull request's page, whose comments are only here since its forge takes
/// none.
struct Shown {
    projects: Entity<Projects>,
    pull: PullRequestSummary,
    on_forge: Entity<LivePullRequest>,
}

impl Shown {
    fn new(cx: &mut TestAppContext) -> (Self, &mut VisualTestContext) {
        init(cx);
        let git = Arc::new(FakeGit::default());
        let (pull, forge, on_forge) = cx.update(|cx| reading::everyday_on_forge(&git, |_| {}, cx));
        let token = TokenSource::Cli;
        forge.fail_writes(Some(WriteProblem::ReadOnly { token }));
        let projects = cx.new(|_| trusting(git));
        let shown = Self {
            projects,
            pull,
            on_forge,
        };
        let (_, cx) = cx.add_window_view(|_, cx| shown.page(cx));
        cx.simulate_resize(size(px(1200.), px(900.)));
        settle(cx);
        (shown, cx)
    }

    fn page(&self, cx: &mut Context<ReadingView>) -> ReadingView {
        let (pull, on_forge) = (self.pull.clone(), self.on_forge.clone());
        let projects = self.projects.clone();
        let sign_in = cx.new(|_| SignIn::unanswered());
        ReadingView::pull_request(pull, on_forge, TARKKA_ROOT.into(), projects, sign_in, cx)
    }

    /// Closes the page that shows and opens the pull request again.
    fn open_again(&self, cx: &mut VisualTestContext) -> Entity<ReadingView> {
        close(cx);
        let view = cx.update(|window, cx| window.replace_root(cx, |_, cx| self.page(cx)));
        settle(cx);
        view
    }
}

fn close(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.replace_root(cx, |_, _| gpui::Empty));
    settle(cx);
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
    let (shown, cx) = Shown::new(cx);
    let view = shown.open_again(cx);
    view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle, cx));
    press(cx, "space down c");
    cx.simulate_input("Why this version?");
    press(cx, &secondary("enter"));
    view.update(cx, |view, cx| {
        let id = view.comments.unsent().next().unwrap().id;
        view.comments.get_mut(id).unwrap().included = false;
        view.mark_pending(cx);
    });
    press(cx, "down c");
    cx.simulate_input("Half a thou");
    drop(view);

    let kept = [("Why this version?".to_string(), on_line(2), false)];
    let line = DiffLine::New(3);
    let written = Some(("Half a thou".to_string(), (line, line)));
    let view = shown.open_again(cx);
    assert_eq!(unsent(&view, cx), kept);
    assert_eq!(view.read_with(cx, |view, cx| view.written(cx)), written);
    drop(view);
    close(cx);
    // Closes before its files are there.
    cx.update(|window, cx| {
        window.replace_root(cx, |_, cx| shown.page(cx));
        window.replace_root(cx, |_, _| gpui::Empty);
    });
    let view = shown.open_again(cx);
    assert_eq!(unsent(&view, cx), kept);
    assert_eq!(view.read_with(cx, |view, cx| view.written(cx)), written);
}

/// Leaves a comment on `line` of the manifest from when its text was `was`.
fn left_on(
    line: usize,
    was: impl Fn(&str) -> String,
    cx: &mut TestAppContext,
) -> Vec<(String, ReviewPlace, bool)> {
    let (shown, cx) = Shown::new(cx);
    let view = shown.open_again(cx);
    let (thread, code) = view.read_with(cx, |view, _| {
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
        (thread, code)
    });
    let comment = UnsentComment {
        thread,
        code: Some(code),
        included: true,
        answers: None,
        changes: None,
    };
    shown.on_forge.update(cx, |pull, cx| {
        pull.put(None, comment, "an older commit".into(), true, cx);
    });
    drop(view);
    let view = shown.open_again(cx);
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
