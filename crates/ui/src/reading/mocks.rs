//! The reading view's mocks, on invented pull requests.

use std::{mem, sync::Arc, time::Duration};

use components::after_layout;
use gpui::{
    AnyView, App, AppContext, Context, Entity, Focusable, Modifiers, MouseMoveEvent, Pixels,
    PlatformInput, Window, div, point, prelude::*,
};
use mock::Mock;
use model::{
    Block, CheckState, CommentsOn, CommitOnForge, DiffLine, Document, DropReason, Dropped,
    ForgeCli, ForgeId, ForgeProblem, LivePullRequest, MergeQueue, Mergeable, MergedBy, Projects,
    PullRequest, PullRequestState, QueuePlace, ReviewThread, StateChange, TokenSource, Verdict,
    WriteProblem,
    fixtures::{
        self, FakeForge, FakeGit, FakeLanguageServers, RefusedWrite,
        reading::{self, ChangedFile},
    },
};
use settings::Scope;
use theme::{ActiveTheme, DensityPreset, Dp, dp};

use super::{
    AddComment, FindFile, OpenMerge, PickMoreDown, ReadFile, ReadingView, ShowKeys, StepBack,
    StepForward, Subject, WriteComment, WriteReview,
    comments::{CommentId, Status},
    comments_list::Copying,
    defining::Link,
    lines::RowKind,
    loading::Loading,
    picking::Pick,
    retry::Retry,
    saving::Saving,
    standing::{Confirm, More},
};
use crate::{
    blame::BLAME,
    changed_files::FileLayout,
    editor::{HoverHost as _, Pointed, name_at},
    mock_window,
    popover::PopoverHost as _,
    sign_in::SignIn,
};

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

    /// Has the page rest at once wherever it stops, since a mock's clock holds still.
    fn rest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity();
        after_layout(window, move |window, cx| {
            view.update(cx, |view, cx| {
                let blame = view.blame.as_mut();
                if blame.and_then(|blame| blame.moving.take()).is_some() {
                    cx.notify();
                    view.rest(window, cx);
                }
            });
        });
    }

    /// The card of the commit that `row` is from, once Git has said which that is.
    fn show_blame_card(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.rest_on_blame(row, Duration::ZERO, cx);
        let view = cx.entity();
        if self.beside(row).is_some() {
            return;
        }
        after_layout(window, move |window, cx| {
            view.update(cx, |view, cx| view.show_blame_card(row, window, cx));
        });
    }

    /// On the file with problems.
    fn show_unfinished(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let file = self.unfinished().expect("the pull request has it");
        self.go_to_file(file, window, cx);
    }

    /// That file, and the row and place in its text of the code `on`, once its language server
    /// runs.
    fn analyzed_code(&self, on: &str, cx: &App) -> Option<(Entity<Document>, usize, usize)> {
        let file = self.unfinished().expect("the pull request has it");
        let document = self.files[file].file.document.clone().expect("it's text");
        let read = document.read(cx);
        read.language_server()?;
        let offset = read.text().to_string().find(on).expect("the file has it");
        let line = DiffLine::New(read.text().byte_to_line(offset));
        let row = self.lines.row_of(file, line).expect("it shows");
        Some((document, row, offset))
    }

    /// The name `on` in that file as Ctrl underlines it under the pointer.
    fn show_link(&mut self, on: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((document, row, offset)) = self.analyzed_code(on, cx) else {
            let view = cx.entity();
            return after_layout(window, move |window, cx| {
                view.update(cx, |view, cx| view.show_link(on, window, cx));
            });
        };
        let word = name_at(document.read(cx).text(), offset).expect("it's a name");
        self.link = Some(Link { row, word });
        cx.notify();
    }

    /// The card of the code `on` in that file, once its language server runs. `x` is about where
    /// the code is.
    fn show_code_card(
        &mut self,
        on: &'static str,
        x: Dp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((document, line, offset)) = self.analyzed_code(on, cx) else {
            let view = cx.entity();
            return after_layout(window, move |window, cx| {
                view.update(cx, |view, cx| view.show_code_card(on, x, window, cx));
            });
        };
        let at = Pointed {
            line,
            document,
            offset,
            x: x.to_pixels(window.rem_size()),
            row: 0,
        };
        self.hover_on(at, Duration::ZERO, cx);
    }

    /// On the file that has a comment on all of it.
    pub(crate) fn show_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let then: Then = |view, window, cx| view.go_to_file(3, window, cx);
        once_laid_out(cx.entity(), then, window);
    }

    /// Only does something where the list is folded away.
    pub(crate) fn open_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        once_laid_out(cx.entity(), Self::toggle_list, window);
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
    let source = subject.source();
    let build = |cx: &mut Context<_>| {
        let view = ReadingView::new(subject, read, threads, projects, cx);
        match source {
            Some(source) => {
                let worktree = fixtures::TARKKA_ROOT.into();
                view.keeps_unsent(CommentsOn::Changes { worktree, source }, cx)
            }
            None => view,
        }
    };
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

fn merge(full: &mut PullRequest) {
    full.pull.state = PullRequestState::Merged;
    let number = full.pull.number;
    let last = full.stack.iter().position(|pull| pull.number == number);
    for pull in full.stack.iter_mut().take(last.map_or(0, |last| last + 1)) {
        pull.state = PullRequestState::Merged;
    }
    full.can.clear();
    full.mergeable = None;
    full.merged = Some(MergedBy {
        name: full.me.clone(),
        at: fixtures::as_of() - Duration::from_secs(2 * 60 * 60),
    });
}

/// Two of its checks failed and one is still running. Each has to pass.
fn fail_checks(full: &mut PullRequest) {
    let ended = [
        (
            "test (windows-latest, every feature)",
            CheckState::Failed,
            252,
        ),
        ("mocks", CheckState::Failed, 110),
        ("test (linux)", CheckState::Running, 180),
    ];
    for (check, (name, state, lasted)) in full.checks.iter_mut().zip(ended) {
        let now = fixtures::as_of();
        check.name = name.into();
        check.state = state;
        check.started = Some(now - Duration::from_secs(lasted));
        check.ended = (state == CheckState::Failed).then_some(now);
        check.required = true;
    }
    full.mergeable = Some(Mergeable::Blocked(Block::Checks(3)));
}

/// Everyone went on until it was approved.
fn talk_long(full: &mut PullRequest) {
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

fn add_images(full: &mut PullRequest) {
    talk_long(full);
    let image = |name: &str| format!("https://github.com/user-attachments/assets/{name}");
    full.description = format!(
        "The screen on the pier now says why a boat waits:\n\n\
         <img width=\"1200\" height=\"750\" alt=\"The screen on the north pier\" src=\"{}\" />\n\n\
         It said nothing before, so people left.",
        image("after")
    );
    full.remarks.retain(|remark| !remark.by_bot);
    for remark in &mut full.remarks {
        remark.text = format!(
            "It reads well from the train:\n\n![From the train]({})",
            image("train")
        );
    }
}

/// The everyday one, `with` something about it changed, read from `git`.
fn from_git(
    git: FakeGit,
    with: fn(&mut PullRequest),
    then: Then,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    on_forge(git, with, |_, _, _| {}, then, window, cx)
}

/// The everyday one, with who last changed each line.
fn blamed(then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    crate::declare_settings(cx);
    BLAME.set(true, cx);
    from_git(FakeGit::default(), |_| {}, then, window, cx)
}

/// One whose code a language server finds problems in, once the file with them shows.
fn analyzed(then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|cx| {
        let mut projects = fixtures::trusting(git.clone());
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx);
        projects
    });
    let build = |cx: &mut Context<_>| {
        let (pull, _, on_forge) = reading::unfinished_on_forge(&git, cx);
        let worktree = fixtures::TARKKA_ROOT.into();
        let sign_in = cx.new(|_| SignIn::unanswered());
        ReadingView::pull_request(pull, on_forge, worktree, projects, sign_in, cx)
    };
    show(build, then, window, cx)
}

/// The same, once `set_up` changed how its forge answers.
fn on_forge(
    git: FakeGit,
    with: fn(&mut PullRequest),
    set_up: impl FnOnce(&FakeForge, &Entity<LivePullRequest>, &mut App),
    then: Then,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let git = Arc::new(git);
    let projects = cx.new(|_| {
        let mut projects = fixtures::trusting(git.clone());
        projects.as_of = Some(fixtures::as_of());
        projects
    });
    let build = |cx: &mut Context<_>| everyday_from(&git, with, set_up, projects, cx);
    show(build, then, window, cx)
}

/// `git` has to be what `projects` reads through.
pub(crate) fn everyday_from(
    git: &FakeGit,
    with: fn(&mut PullRequest),
    set_up: impl FnOnce(&FakeForge, &Entity<LivePullRequest>, &mut App),
    projects: Entity<Projects>,
    cx: &mut Context<ReadingView>,
) -> ReadingView {
    let (pull, forge, on_forge) = reading::everyday_on_forge(git, with, cx);
    set_up(&forge, &on_forge, cx);
    let worktree = fixtures::TARKKA_ROOT.into();
    let sign_in = cx.new(|_| SignIn::unanswered());
    let mut view = ReadingView::pull_request(pull, on_forge, worktree, projects, sign_in, cx)
        .blames(fixtures::TARKKA_ROOT.into(), Scope::Everywhere, cx);
    view.came_from("All open".into(), cx);
    view
}

/// The ferry company's retries of card payments, with no list to go back to.
fn payments(then: Then, window: &mut Window, cx: &mut App) -> Entity<ReadingView> {
    let projects = website_demo::projects(cx);
    let projects = cx.new(|_| projects);
    let build = |cx: &mut Context<_>| {
        let (pull, on_forge) = website_demo::live(website_demo::PAYMENTS, cx);
        let sign_in = cx.new(|_| SignIn::unanswered());
        let worktree = website_demo::ROOT.into();
        ReadingView::pull_request(pull, on_forge, worktree, projects, sign_in, cx)
    };
    let view = show(build, then, window, cx);
    view.downcast().expect("it is one")
}

/// Its forge hasn't answered yet, and it's slow enough for a spinner.
fn opening(window: &mut Window, cx: &mut App) -> Entity<ReadingView> {
    let never = |_: &FakeForge, pull: &Entity<LivePullRequest>, cx: &mut App| {
        mem::forget(pull.update(cx, |pull, cx| pull.hold(cx)));
    };
    let view = on_forge(FakeGit::default(), |_| {}, never, |_, _, _| {}, window, cx);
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

/// A pull request that got two more commits after the one that's on the page.
fn behind(then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    let pushed = |full: &mut PullRequest| {
        let newest = full.commits[0].clone();
        let earlier = ["read", "earlier"].map(|sha| CommitOnForge {
            sha: sha.into(),
            ..newest.clone()
        });
        full.commits.splice(0..0, earlier);
    };
    let read_before: Then = |view, _, cx| {
        if let Some(pull_request) = &mut view.pull_request {
            pull_request.commits.head = "read".into();
        }
        cx.notify();
    };
    let view = from_git(FakeGit::default(), pushed, read_before, window, cx);
    if let Ok(view) = view.clone().downcast() {
        once_read(view, read_before, then, window);
    }
    view
}

/// Waits for the files too, which the browser is still reading on its first frames.
fn once_read(view: Entity<ReadingView>, first: Then, then: Then, window: &Window) {
    after_layout(window, move |window, cx| {
        if matches!(view.read(cx).loading, Loading::Done { .. }) {
            view.update(cx, |view, cx| first(view, window, cx));
            once_laid_out(view, then, window);
        } else {
            once_read(view, first, then, window);
        }
    });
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

/// With a comment and a summary, and the form open.
fn reviewing(with: fn(&mut PullRequest), then: Then, window: &mut Window, cx: &mut App) -> AnyView {
    let view = from_git(
        FakeGit::default(),
        with,
        |view, window, cx| {
            step(view, 1, window, cx);
            comment(view, 1, "Say which berth this is.", window, cx);
            view.add_comment(&AddComment, window, cx);
            view.write_review(&WriteReview, window, cx);
            let text = "Two small things, nothing that has to wait.";
            view.change_review(|review| review.text = text.into(), cx);
        },
        window,
        cx,
    );
    if let Ok(view) = view.clone().downcast() {
        once_laid_out(view, then, window);
    }
    view
}

/// `place` is where it is in the queue, whether its checks run, and how many minutes are left.
fn add_queue(full: &mut PullRequest, place: Option<(usize, bool, u64)>) {
    let minutes = |minutes| Some(Duration::from_secs(minutes * 60));
    if place.is_some() {
        full.mergeable = None;
        full.can.insert(0, StateChange::LeaveQueue);
    }
    full.queue = Some(MergeQueue {
        wait: minutes(12),
        place: place.map(|(position, checking, left)| QueuePlace {
            position: Some(position),
            checking,
            left: minutes(left),
            mine: true,
        }),
        dropped: None,
    });
}

fn open_merge(view: &mut ReadingView, window: &mut Window, cx: &mut Context<ReadingView>) {
    view.open_merge(&OpenMerge, window, cx);
}

/// Its forge gives no answer.
fn send_unanswered(view: &mut ReadingView, _: &mut Window, cx: &mut Context<ReadingView>) {
    if let Some(pull_request) = &view.pull_request {
        mem::forget((pull_request.forge).update(cx, |pull, cx| pull.hold(cx)));
    }
    view.send_review(cx);
}

/// As when its forge answers with `error` to sending it.
fn refuse_review(error: anyhow::Error, view: &ReadingView, cx: &mut Context<ReadingView>) {
    if let Some(pull_request) = &view.pull_request {
        (pull_request.forge).update(cx, |pull, cx| pull.refuse_review(error, cx));
    }
}

/// The thread that [`open_thread`] opens.
const THREAD: CommentId = 0;

fn open_thread(view: &mut ReadingView, window: &mut Window, cx: &mut Context<ReadingView>) {
    view.go_to_comment(THREAD, window, cx);
    view.toggle_thread(THREAD, cx);
}

/// Puts the pointer on the card of the thread that [`open_thread`] opens.
fn point_at_thread(window: &Window, cx: &mut Context<ReadingView>) {
    let view = cx.entity();
    cx.notify();
    after_layout(window, move |window, cx| {
        view.update(cx, |_, cx| cx.notify());
        // The page is where it was sent by the end of this one.
        after_layout(window, move |window, cx| {
            let Some(card) = view.read(cx).on_card(THREAD, window) else {
                return;
            };
            let moved = MouseMoveEvent {
                position: card,
                pressed_button: None,
                modifiers: Modifiers::none(),
            };
            window.dispatch_event(PlatformInput::MouseMove(moved), cx);
        });
    });
}

/// As when the forge answers with `error` to resolving a thread.
fn refuse_resolving(error: anyhow::Error, view: &ReadingView, cx: &mut Context<ReadingView>) {
    if let Some(pull_request) = &view.pull_request {
        (pull_request.forge).update(cx, |forge, cx| forge.refuse_resolving(error, cx));
    }
}

fn write_reply(view: &mut ReadingView, window: &mut Window, cx: &mut Context<ReadingView>) {
    view.start_reply(THREAD, window, cx);
    let comment = view.comments.get(THREAD);
    let on_forge = comment.and_then(|comment| comment.thread.on_forge.as_ref());
    if let (Some(pull_request), Some(on_forge)) = (&view.pull_request, on_forge) {
        (pull_request.forge).update(cx, |forge, cx| {
            forge.write_reply(&on_forge.id, REPLY.into(), cx)
        });
    }
}

fn send_reply_without_an_answer(
    view: &mut ReadingView,
    window: &mut Window,
    cx: &mut Context<ReadingView>,
) {
    if let Some(pull_request) = &view.pull_request {
        mem::forget((pull_request.forge).update(cx, |forge, cx| forge.hold(cx)));
    }
    view.add_reply(THREAD, window, cx);
}

const REPLY: &str = "Naming the order would do, thanks.";

/// Adds a reply to the thread that [`open_thread`] opens. The reply is in the person's review.
fn add_waiting_reply(full: &mut PullRequest) {
    let mut said = full.threads[0].comments[1].clone();
    (said.author, said.text) = (full.me.to_string(), REPLY.into());
    if let Some(on_forge) = &mut said.on_forge {
        on_forge.id = waiting_reply();
        on_forge.pending = true;
    }
    full.threads[0].comments.push(said);
}

fn waiting_reply() -> ForgeId {
    ForgeId("reply".into())
}

fn refuse_deleting_reply(view: &mut ReadingView, cx: &mut Context<ReadingView>) {
    let Some(forge) = view
        .pull_request
        .as_ref()
        .map(|pull_request| pull_request.forge.clone())
    else {
        return;
    };
    mem::forget(forge.update(cx, |forge, cx| forge.hold(cx)));
    view.delete_reply(THREAD, &waiting_reply(), cx);
    let offline = ForgeProblem::Offline.into();
    forge.update(cx, |forge, cx| forge.refuse_deleting_reply(offline, cx));
}

/// Writes one a few lines past the last change in its file.
fn far_comment(view: &mut ReadingView, window: &mut Window, cx: &mut Context<ReadingView>) {
    const FILE: usize = 2;
    let line = DiffLine::New(26);
    view.reveal(FILE, 0..400, cx);
    view.go_to_file(FILE, window, cx);
    view.pick = Some(Pick {
        file: FILE,
        from: line,
        to: line,
    });
    comment(
        view,
        0,
        "This is always false. Is a boat boarding until it leaves?",
        window,
        cx,
    );
}

/// Writes one on the first change that its forge gives no answer to.
fn unanswered_comment(view: &mut ReadingView, window: &mut Window, cx: &mut Context<ReadingView>) {
    if let Some(pull_request) = &view.pull_request {
        mem::forget((pull_request.forge).update(cx, |pull, cx| pull.hold(cx)));
    }
    step(view, 1, window, cx);
    comment(view, 1, "Say which berth this is.", window, cx);
    view.add_comment(&AddComment, window, cx);
}

/// Writes one on the first change that its forge answers with `error`.
fn refused_comment(
    error: anyhow::Error,
    view: &mut ReadingView,
    window: &mut Window,
    cx: &mut Context<ReadingView>,
) {
    unanswered_comment(view, window, cx);
    if let Some(pull_request) = &view.pull_request {
        (pull_request.forge).update(cx, |pull, cx| pull.refuse(error, cx));
    }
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
    view.hold(row.map(|row| (row - 3, Pixels::ZERO)));
    view.pinned = false;
}

/// Comments beside the code they're on, ticked to go to an agent. Whatever closes the list opens it
/// again.
fn for_an_agent(window: &mut Window, cx: &mut App) -> AnyView {
    /// The one about charging twice.
    const FIRST: usize = 2;
    let list: Then = |view, _, cx| view.open_comments(Status::OnForge, cx);
    let choose: Then = |view, window, cx| step(view, FIRST, window, cx);
    let view = payments(|_, _, _| {}, window, cx);
    view.update(cx, |view, _| view.listed_beside = true);
    once_read(view.clone(), list, choose, window);
    let mut opened = false;
    cx.observe(&view, move |view, cx| {
        let open = view.read(cx).comment_list.is_open();
        if opened && !open {
            view.update(cx, |view, cx| view.open_comments(Status::OnForge, cx));
        }
        opened |= open;
    })
    .detach();
    let draw = move |cx: &App| {
        let title_row = cx.density().row_height + dp(10.);
        let page = div().flex().flex_1().min_h_0().mt(-title_row);
        let page = page.child(view.clone());
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .child(page)
            .into_any_element()
    };
    mock_window::alone(draw, cx)
}

pub(crate) fn mocks() -> Vec<Mock> {
    vec![
        mock_window::website("review", |window, cx| {
            payments(|_, _, _| {}, window, cx).into()
        }),
        mock_window::website("agent", for_an_agent),
        mock_window::mock("reading", "everyday", |window, cx| {
            everyday(|_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "pull_request", |window, cx| {
            from_git(FakeGit::default(), |_| {}, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "new_commits", |window, cx| {
            behind(|view, window, cx| step(view, 1, window, cx), window, cx)
        }),
        mock_window::mock("reading", "new_commits_coming", |window, cx| {
            behind(|view, _, _| view.retry = Retry::Slow, window, cx)
        }),
        mock_window::mock("reading", "new_commits_review", |window, cx| {
            let then: Then = |view, window, cx| view.write_review(&WriteReview, window, cx);
            behind(then, window, cx)
        }),
        mock_window::mock("reading", "review", |window, cx| {
            reviewing(|_| {}, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "review_nothing_written", |window, cx| {
            let then: Then = |view, window, cx| view.write_review(&WriteReview, window, cx);
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "review_own", |window, cx| {
            let own = |full: &mut PullRequest| full.me = full.pull.author.clone();
            reviewing(own, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "review_comment_not_saved", |window, cx| {
            let then: Then = |view, window, cx| {
                refused_comment(ForgeProblem::Offline.into(), view, window, cx);
                view.write_review(&WriteReview, window, cx);
            };
            reviewing(|_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "review_editing", |window, cx| {
            let then: Then = |view, window, cx| {
                let first = view.comments.unsent().next().map(|comment| comment.id);
                if let Some(id) = first {
                    view.edit_comment(id, window, cx);
                }
                view.write_review(&WriteReview, window, cx);
            };
            reviewing(|_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "review_sending", |window, cx| {
            reviewing(|_| {}, send_unanswered, window, cx)
        }),
        mock_window::mock("reading", "review_not_sent", |window, cx| {
            let then: Then = |view, _, cx| refuse_review(ForgeProblem::Offline.into(), view, cx);
            reviewing(|_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "review_not_sent_closed", |window, cx| {
            let then: Then = |view, _, cx| {
                refuse_review(ForgeProblem::Offline.into(), view, cx);
                view.close_review(cx);
            };
            reviewing(|_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "review_sent", |window, cx| {
            let then: Then = |view, _, cx| view.send_review(cx);
            reviewing(|_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "pull_request_checks_failed", |window, cx| {
            from_git(FakeGit::default(), fail_checks, |_, _, _| {}, window, cx)
        }),
        // Its checks and reviewers wouldn't fit on one line.
        mock_window::fixed(
            "reading",
            "pull_request_checks_failed_small",
            |window, cx| from_git(FakeGit::default(), fail_checks, |_, _, _| {}, window, cx),
        )
        .size(360., 640.),
        mock_window::mock("reading", "pull_request_stacked", |window, cx| {
            from_git(
                FakeGit::default(),
                fixtures::pull_requests::stack,
                |_, _, _| {},
                window,
                cx,
            )
        }),
        // With no room for a column, under the title.
        mock_window::fixed("reading", "pull_request_blocked_small", |window, cx| {
            let on_closed = |full: &mut PullRequest| {
                fixtures::pull_requests::stack(full);
                full.stack[1].state = PullRequestState::Closed;
            };
            from_git(FakeGit::default(), on_closed, |_, _, _| {}, window, cx)
        })
        .size(720., 480.),
        mock_window::mock("reading", "pull_request_unknown", |window, cx| {
            let unknown = |full: &mut PullRequest| full.mergeable = Some(Mergeable::Unknown);
            from_git(FakeGit::default(), unknown, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "pull_request_draft", |window, cx| {
            let draft = |full: &mut PullRequest| full.change(StateChange::ConvertToDraft);
            from_git(FakeGit::default(), draft, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "pull_request_closed", |window, cx| {
            let closed = |full: &mut PullRequest| {
                fixtures::pull_requests::stack(full);
                full.change(StateChange::Close);
            };
            from_git(FakeGit::default(), closed, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "pull_request_merged", |window, cx| {
            from_git(FakeGit::default(), merge, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "pull_request_merged_in_stack", |window, cx| {
            let merged = |full: &mut PullRequest| {
                fixtures::pull_requests::stack(full);
                merge(full);
            };
            from_git(FakeGit::default(), merged, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "merge", |window, cx| {
            from_git(FakeGit::default(), |_| {}, open_merge, window, cx)
        }),
        mock_window::mock("reading", "merge_stack", |window, cx| {
            let stack = fixtures::pull_requests::stack;
            from_git(FakeGit::default(), stack, open_merge, window, cx)
        }),
        mock_window::mock("reading", "merge_rebase", |window, cx| {
            let rebase = |full: &mut PullRequest| full.ways.reverse();
            from_git(FakeGit::default(), rebase, open_merge, window, cx)
        }),
        mock_window::mock("reading", "merge_blocked", |window, cx| {
            from_git(FakeGit::default(), fail_checks, open_merge, window, cx)
        }),
        mock_window::mock("reading", "merge_no_way", |window, cx| {
            let no_way = |full: &mut PullRequest| {
                full.ways.clear();
                full.mergeable = Some(Mergeable::Blocked(Block::NoWay));
            };
            from_git(FakeGit::default(), no_way, open_merge, window, cx)
        }),
        mock_window::mock("reading", "merge_new_commits", |window, cx| {
            behind(open_merge, window, cx)
        }),
        mock_window::mock("reading", "merge_under_way", |window, cx| {
            let then: Then = |view, window, cx| {
                open_merge(view, window, cx);
                if let Some(pull_request) = &view.pull_request {
                    mem::forget((pull_request.forge).update(cx, |pull, cx| pull.hold(cx)));
                }
                view.merge(cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "merge_done", |window, cx| {
            let then: Then = |view, window, cx| {
                open_merge(view, window, cx);
                view.merge(cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "merge_failed", |window, cx| {
            let offline = |forge: &FakeForge, _: &_, _: &mut _| {
                forge.fail_writes(Some(WriteProblem::Unanswered));
                forge.lose_writes();
            };
            let then: Then = |view, window, cx| {
                open_merge(view, window, cx);
                view.merge(cx);
            };
            on_forge(FakeGit::default(), |_| {}, offline, then, window, cx)
        }),
        mock_window::mock("reading", "merge_through_queue", |window, cx| {
            let stack = |full: &mut PullRequest| {
                fixtures::pull_requests::stack(full);
                add_queue(full, None);
            };
            from_git(FakeGit::default(), stack, open_merge, window, cx)
        }),
        mock_window::mock("reading", "pull_request_queued", |window, cx| {
            let third = |full: &mut PullRequest| {
                add_queue(full, Some((3, false, 12)));
            };
            from_git(FakeGit::default(), third, |_, _, _| {}, window, cx)
        }),
        mock_window::fixed("reading", "pull_request_queued_small", |window, cx| {
            let first = |full: &mut PullRequest| add_queue(full, Some((1, true, 4)));
            from_git(FakeGit::default(), first, |_, _, _| {}, window, cx)
        })
        .size(720., 480.),
        mock_window::mock("reading", "pull_request_dropped", |window, cx| {
            let dropped = |full: &mut PullRequest| {
                full.queue = Some(MergeQueue {
                    dropped: Some(Dropped {
                        at: fixtures::as_of() - Duration::from_secs(4 * 60),
                        why: DropReason::ChecksFailed,
                    }),
                    ..MergeQueue::default()
                });
            };
            from_git(FakeGit::default(), dropped, |_, _, _| {}, window, cx)
        }),
        mock_window::fixed("reading", "pull_request_merged_small", |window, cx| {
            from_git(FakeGit::default(), merge, |_, _, _| {}, window, cx)
        })
        .size(720., 480.),
        mock_window::mock("reading", "pull_request_more", |window, cx| {
            let then: Then = |view, window, cx| view.open_popover(More, window, cx);
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "pull_request_closing", |window, cx| {
            let then: Then =
                |view, window, cx| view.open_popover(Confirm(StateChange::Close), window, cx);
            let stack = fixtures::pull_requests::stack;
            from_git(FakeGit::default(), stack, then, window, cx)
        }),
        mock_window::mock("reading", "pull_request_leaving_queue", |window, cx| {
            let queued = |full: &mut PullRequest| {
                fixtures::pull_requests::stack(full);
                add_queue(full, Some((3, false, 12)));
            };
            let then: Then =
                |view, window, cx| view.open_popover(Confirm(StateChange::LeaveQueue), window, cx);
            from_git(FakeGit::default(), queued, then, window, cx)
        }),
        mock_window::mock("reading", "pull_request_not_changed", |window, cx| {
            let offline = |forge: &FakeForge, _: &_, _: &mut _| {
                forge.fail_writes(Some(WriteProblem::Unanswered));
                forge.lose_writes();
            };
            let then: Then = |view, _, cx| view.change_state_now(StateChange::ConvertToDraft, cx);
            on_forge(FakeGit::default(), |_| {}, offline, then, window, cx)
        }),
        // Just enough room for what's under the title to stay on one line.
        mock_window::fixed("reading", "pull_request_long_branch", |window, cx| {
            let long = |full: &mut PullRequest| {
                full.pull.head = "ragna/hold-the-berth-while-a-late-boat-comes-in-from-sea".into();
            };
            from_git(FakeGit::default(), long, |_, _, _| {}, window, cx)
        })
        .size(1145., 600.),
        // Everyone went on until it was approved.
        mock_window::fixed("reading", "pull_request_talk", |window, cx| {
            from_git(FakeGit::default(), talk_long, |_, _, _| {}, window, cx)
        })
        .size(1100., 800.),
        // Everyone has a profile picture except coverage-bot, which shows its pattern.
        mock_window::fixed("reading", "pull_request_pictures", |window, cx| {
            crate::people::init(cx);
            let then: Then = |view, _, cx| view.toggle_others(cx);
            from_git(FakeGit::default(), talk_long, then, window, cx)
        })
        .size(1100., 1400.),
        mock_window::mock("reading", "pull_request_images", |window, cx| {
            from_git(FakeGit::default(), add_images, |_, _, _| {}, window, cx)
        }),
        mock_window::mock("reading", "pull_request_image_gallery", |window, cx| {
            let then: Then = |view, window, cx| {
                let train = "https://github.com/user-attachments/assets/train";
                view.show_image(train, window, cx);
            };
            from_git(FakeGit::default(), add_images, then, window, cx)
        }),
        // Everything besides the reviews.
        mock_window::fixed("reading", "pull_request_others", |window, cx| {
            let then: Then = |view, _, cx| view.toggle_others(cx);
            from_git(FakeGit::default(), talk_long, then, window, cx)
        })
        .size(1100., 1400.),
        // Comments and no review yet, too long for the page.
        mock_window::fixed("reading", "pull_request_unreviewed", |window, cx| {
            let unreviewed = |full: &mut PullRequest| {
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
                view.show_overview(full.into(), cx);
            });
            view.into()
        }),
        mock_window::mock("reading", "pull_request_opening", |window, cx| {
            opening(window, cx).into()
        }),
        mock_window::mock("reading", "pull_request_unopened", |window, cx| {
            let offline =
                |forge: &FakeForge, _: &_, _: &mut _| forge.fail(Some(ForgeProblem::Offline));
            on_forge(
                FakeGit::default(),
                |_| {},
                offline,
                |_, _, _| {},
                window,
                cx,
            )
        }),
        mock_window::mock("reading", "pull_request_signed_out", |window, cx| {
            mock_window::set_terminals(cx);
            let cli = ForgeCli::Installed;
            let signed_out = move |forge: &FakeForge, _: &_, _: &mut _| {
                forge.fail(Some(ForgeProblem::NoToken { cli }))
            };
            on_forge(
                FakeGit::default(),
                |_| {},
                signed_out,
                |_, _, _| {},
                window,
                cx,
            )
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
        mock_window::mock("reading", "thread", |window, cx| {
            let then: Then = |view, window, cx| {
                open_thread(view, window, cx);
                point_at_thread(window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "line_menu", |window, cx| {
            let then: Then = |view, window, cx| {
                step(view, 1, window, cx);
                view.pick_more_down(&PickMoreDown, window, cx);
                let at = point(dp(560.), dp(156.)).map(|it| it.to_pixels(window.rem_size()));
                view.open_line_menu(at, window, cx);
                view.line_menu.highlight(Some(0));
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "problems", |window, cx| {
            analyzed(
                |view, window, cx| view.show_unfinished(window, cx),
                window,
                cx,
            )
        }),
        mock_window::mock("reading", "hover", |window, cx| {
            let then: Then = |view, window, cx| {
                view.show_unfinished(window, cx);
                view.show_code_card("waiting(&hold", dp(185.), window, cx);
            };
            analyzed(then, window, cx)
        }),
        mock_window::mock("reading", "hover_problem", |window, cx| {
            let then: Then = |view, window, cx| {
                view.show_unfinished(window, cx);
                view.show_code_card("nme", dp(430.), window, cx);
            };
            analyzed(then, window, cx)
        }),
        mock_window::mock("reading", "language_link", |window, cx| {
            let then: Then = |view, window, cx| {
                view.show_unfinished(window, cx);
                view.show_link("waiting(&hold", window, cx);
            };
            analyzed(then, window, cx)
        }),
        mock_window::mock("reading", "blame", |window, cx| {
            let then: Then = |view, window, cx| {
                view.go_to_file(4, window, cx);
                view.rest(window, cx);
            };
            blamed(then, window, cx)
        }),
        mock_window::mock("reading", "blame_writing", |window, cx| {
            let then: Then = |view, window, cx| {
                step(view, 1, window, cx);
                comment(view, 1, "Keep these in one place.", window, cx);
                view.rest(window, cx);
            };
            blamed(then, window, cx)
        }),
        mock_window::mock("reading", "blame_card", |window, cx| {
            let then: Then = |view, window, cx| {
                step(view, 1, window, cx);
                let row = view.lines.changes[view.current].rows.start;
                view.show_blame_card(row, window, cx);
                view.rest(window, cx);
            };
            blamed(then, window, cx)
        }),
        mock_window::mock("reading", "thread_closed", |window, cx| {
            let then: Then = |view, window, cx| {
                view.go_to_comment(THREAD, window, cx);
                point_at_thread(window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "thread_resolved", |window, cx| {
            let then: Then = |view, window, cx| {
                open_thread(view, window, cx);
                view.turn_resolved(THREAD, cx);
                point_at_thread(window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "thread_not_resolved", |window, cx| {
            let then: Then = |view, window, cx| {
                open_thread(view, window, cx);
                view.turn_resolved(THREAD, cx);
                refuse_resolving(ForgeProblem::Offline.into(), view, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "reply", |window, cx| {
            let then: Then = |view, window, cx| {
                open_thread(view, window, cx);
                write_reply(view, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "reply_in_review", |window, cx| {
            let then: Then = |view, window, cx| {
                step(view, 1, window, cx);
                comment(view, 1, "Say which berth this is.", window, cx);
                view.add_comment(&AddComment, window, cx);
                open_thread(view, window, cx);
                write_reply(view, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "reply_not_sent_yet", |window, cx| {
            from_git(
                FakeGit::default(),
                add_waiting_reply,
                open_thread,
                window,
                cx,
            )
        }),
        mock_window::mock("reading", "reply_not_sent_yet_edited", |window, cx| {
            let then: Then = |view, window, cx| {
                open_thread(view, window, cx);
                view.edit_reply(THREAD, &waiting_reply(), window, cx);
            };
            from_git(FakeGit::default(), add_waiting_reply, then, window, cx)
        }),
        mock_window::mock("reading", "reply_not_sent_yet_not_deleted", |window, cx| {
            let then: Then = |view, window, cx| {
                open_thread(view, window, cx);
                refuse_deleting_reply(view, cx);
            };
            from_git(FakeGit::default(), add_waiting_reply, then, window, cx)
        }),
        mock_window::mock("reading", "reply_sent", |window, cx| {
            let then: Then = |view, window, cx| {
                open_thread(view, window, cx);
                write_reply(view, window, cx);
                view.add_reply(THREAD, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "reply_failed", |window, cx| {
            let then: Then = |view, window, cx| {
                open_thread(view, window, cx);
                write_reply(view, window, cx);
                send_reply_without_an_answer(view, window, cx);
                if let Some(pull_request) = &view.pull_request {
                    let offline = ForgeProblem::Offline.into();
                    (pull_request.forge).update(cx, |forge, cx| forge.refuse_reply(offline, cx));
                }
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "reply_listed", |window, cx| {
            let then: Then = |view, window, cx| {
                view.open_comments(Status::OnForge, cx);
                step(view, 3, window, cx);
                write_reply(view, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "thread_listed", |window, cx| {
            let then: Then = |view, window, cx| {
                view.open_comments(Status::OnForge, cx);
                step(view, 3, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "thread_resolved_listed", |window, cx| {
            let then: Then = |view, window, cx| {
                view.open_comments(Status::OnForge, cx);
                for resolves in [true, false, true] {
                    step(view, 1, window, cx);
                    if let Some(id) = view.comment_list.chosen().filter(|_| resolves) {
                        view.turn_resolved(id, cx);
                    }
                }
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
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
        mock_window::mock("reading", "pull_request_writing", |window, cx| {
            let then: Then = |view, window, cx| {
                step(view, 1, window, cx);
                comment(view, 1, "Say which berth this is.", window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        // On a line that GitHub takes no comments on.
        mock_window::mock("reading", "pull_request_far", |window, cx| {
            from_git(FakeGit::default(), |_| {}, far_comment, window, cx)
        }),
        mock_window::mock("reading", "pull_request_on_file", |window, cx| {
            let then: Then = |view, window, cx| {
                far_comment(view, window, cx);
                view.add_comment(&AddComment, window, cx);
                let id = view.comments.unsent().next().unwrap().id;
                view.go_to_comment(id, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "pull_request_no_place", |window, cx| {
            let then: Then = |view, window, cx| {
                refused_comment(WriteProblem::NoPlace.into(), view, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        // Its forge is slow to take it.
        mock_window::mock("reading", "pull_request_saving", |window, cx| {
            let then: Then = |view, window, cx| {
                unanswered_comment(view, window, cx);
                let id = view.comments.unsent().next().unwrap().id;
                view.comments.get_mut(id).unwrap().saving = Saving::Slow;
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        mock_window::mock("reading", "pull_request_unsaved", |window, cx| {
            let then: Then = |view, window, cx| {
                refused_comment(ForgeProblem::Offline.into(), view, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        // The longest reason, in the list.
        mock_window::mock("reading", "pull_request_unsaved_listed", |window, cx| {
            let then: Then = |view, window, cx| {
                let token = TokenSource::Variable("GH_TOKEN");
                refused_comment(WriteProblem::ReadOnly { token }.into(), view, window, cx);
                view.open_comments(Status::Unsent, cx);
                step(view, 1, window, cx);
            };
            from_git(FakeGit::default(), |_| {}, then, window, cx)
        }),
        // Long names in the smallest window, and nothing written.
        mock_window::fixed("reading", "pull_request_bare", |window, cx| {
            let bare = |full: &mut PullRequest| {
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
            from_git(
                FakeGit::default(),
                |_| {},
                |view, window, cx| {
                    view.toggle_thread(0, cx);
                    step(view, 6, window, cx);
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
            from_git(
                FakeGit::default(),
                |_| {},
                |view, window, cx| {
                    view.open_comments(Status::OnForge, cx);
                    step(view, 2, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "comments_copied", |window, cx| {
            from_git(
                FakeGit::default(),
                |_| {},
                |view, window, cx| {
                    view.open_comments(Status::OnForge, cx);
                    view.copy(Copying::Included, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "comments_resolved", |window, cx| {
            from_git(
                FakeGit::default(),
                |_| {},
                |view, window, cx| {
                    view.open_comments(Status::OnForge, cx);
                    view.show_resolved(cx);
                    step(view, 11, window, cx);
                },
                window,
                cx,
            )
        }),
        mock_window::fixed("reading", "comments_unsent", |window, cx| {
            from_git(
                FakeGit::default(),
                |_| {},
                |view, window, cx| {
                    step(view, 2, window, cx);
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
            from_git(
                FakeGit::default(),
                |_| {},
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
        mock_window::mock("reading", "copied", |window, cx| {
            let read = files(reading::everyday(cx));
            let then: Then = |view, window, cx| {
                step(view, 3, window, cx);
                for (down, text) in [(0, "Keep these in one place."), (2, "Say which pier.")] {
                    comment(view, down, text, window, cx);
                    view.add_comment(&AddComment, window, cx);
                }
                view.open_comments(Status::Unsent, cx);
                view.copy(Copying::Included, window, cx);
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
