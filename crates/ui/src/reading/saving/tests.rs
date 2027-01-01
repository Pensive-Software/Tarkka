use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{
    AppContext as _, Entity, Focusable as _, Modifiers, Pixels, Point, TestAppContext,
    VisualTestContext, size,
};
use model::{
    DiffLine, ForgeBackend as _, ForgeProblem, ForgeRepository, LivePullRequest, NewReview,
    Projects, PullRequest, PullRequestSummary, SAVE_AGAIN_AFTER, UnsentPage,
    fixtures::{FakeForge, FakeGit, TARKKA_ROOT, reading, trusting},
};

use super::*;
use crate::{
    reading::{
        all_unsent, lines::PageRow, moving::GLIDE, picking::Pick, replying::tests::Saved,
        tests::settle,
    },
    sign_in::SignIn,
    test_support::{click, init, px, run_frames, secondary},
};

/// A window that shows a pull request's page, which can close and open again.
pub(in crate::reading) struct Shown<'a> {
    pub git: Arc<FakeGit>,
    projects: Entity<Projects>,
    pub pull: PullRequestSummary,
    pub forge: Arc<FakeForge>,
    pub repository: ForgeRepository,
    pub on_forge: Entity<LivePullRequest>,
    /// `None` while it's closed.
    view: Option<Entity<ReadingView>>,
    pub cx: &'a mut VisualTestContext,
}

impl<'a> Shown<'a> {
    pub fn new(cx: &'a mut TestAppContext) -> Self {
        Self::with(|_| {}, cx)
    }

    /// `with` changes something about the pull request.
    pub fn with(with: fn(&mut PullRequest), cx: &'a mut TestAppContext) -> Self {
        init(cx);
        let git = Arc::new(FakeGit::default());
        let sample = cx.update(|cx| reading::everyday_on_forge(&git, with, cx));
        let (pull, forge, on_forge) = sample;
        let repository = on_forge.read_with(cx, |pull, _| pull.repository().clone());
        let projects = cx.new(|_| trusting(git.clone()));
        let (_, cx) = cx.add_window_view(|_, _| gpui::Empty);
        cx.simulate_resize(size(px(1200.), px(900.)));
        cx.update(|window, _| window.activate_window());
        let mut shown = Self {
            git,
            projects,
            pull,
            forge,
            repository,
            on_forge,
            view: None,
            cx,
        };
        shown.open();
        shown
    }

    /// Another window on the same pull request.
    pub fn beside(&mut self) -> Shown<'static> {
        let window = self.cx.add_window(|_, _| gpui::Empty);
        let cx = VisualTestContext::from_window(window.into(), self.cx);
        cx.simulate_resize(size(px(1200.), px(900.)));
        let mut other = Shown {
            git: self.git.clone(),
            projects: self.projects.clone(),
            pull: self.pull.clone(),
            forge: self.forge.clone(),
            repository: self.repository.clone(),
            on_forge: self.on_forge.clone(),
            view: None,
            cx: Box::leak(Box::new(cx)),
        };
        other.open();
        other
    }

    pub fn open(&mut self) {
        let (pull, on_forge) = (self.pull.clone(), self.on_forge.clone());
        let projects = self.projects.clone();
        let view = self.cx.update(|window, cx| {
            window.replace_root(cx, |_, cx| {
                let sign_in = cx.new(|_| SignIn::unanswered());
                ReadingView::pull_request(pull, on_forge, TARKKA_ROOT.into(), projects, sign_in, cx)
            })
        });
        settle(self.cx);
        self.cx
            .update(|window, cx| window.focus(&view.focus_handle(cx), cx));
        self.view = Some(view);
    }

    pub fn close(&mut self) {
        self.view = None;
        self.cx
            .update(|window, cx| window.replace_root(cx, |_, _| gpui::Empty));
        settle(self.cx);
    }

    pub fn view(&self) -> Entity<ReadingView> {
        self.view.clone().unwrap()
    }

    pub fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        settle(self.cx);
    }

    /// Goes to the next change and comments on its first line.
    pub fn comment(&mut self, text: &str) {
        self.press("space c");
        self.finish(text);
    }

    /// Types `text` in the box and adds it.
    pub fn finish(&mut self, text: &str) {
        self.press(&secondary("a"));
        self.cx.simulate_input(text);
        self.press(&secondary("enter"));
    }

    /// Picks `line` of a file whose changes end on line 18, with every line of it shown.
    fn pick(&mut self, line: usize) {
        const FILE: usize = 2;
        self.view().update_in(self.cx, |view, window, cx| {
            view.reveal(FILE, 0..400, cx);
            view.go_to_file(FILE, window, cx);
            let line = DiffLine::New(line - 1);
            view.pick = Some(Pick {
                file: FILE,
                from: line,
                to: line,
            });
        });
        settle(self.cx);
    }

    /// Scrolls to the first comment that isn't sent.
    fn go_to_comment(&mut self) {
        self.view().update_in(self.cx, |view, window, cx| {
            let id = view.comments.unsent().next().unwrap().id;
            view.go_to_comment(id, window, cx);
        });
        settle(self.cx);
    }

    /// The row at the top of the page, what it shows and how far past it the page is.
    fn at_top(&self) -> (usize, PageRow, Pixels) {
        self.view().read_with(self.cx, |view, _| {
            let (row, past) = view.row_at_top().unwrap();
            (row, view.lines.rows[row].clone(), past)
        })
    }

    /// Opens the first thread that's on lines of code. Threads on a whole file start out open.
    pub fn open_thread(&mut self) -> CommentId {
        let id = self.view().update_in(self.cx, |view, window, cx| {
            let on_lines = |comment: &&Comment| !comment.is_on_file();
            let id = view.comments.unresolved().find(on_lines).unwrap().id;
            view.go_to_comment(id, window, cx);
            view.toggle_thread(id, cx);
            id
        });
        settle(self.cx);
        id
    }

    pub fn point_at(&mut self, id: CommentId) {
        let view = self.view();
        let card = view.update_in(self.cx, |view, window, _| view.on_card(id, window));
        self.cx
            .simulate_mouse_move(card.unwrap(), None, Modifiers::none());
        settle(self.cx);
    }

    pub fn point_away(&mut self) {
        self.cx
            .simulate_mouse_move(Point::default(), None, Modifiers::none());
        settle(self.cx);
    }

    pub fn click(&mut self, button: &'static str) {
        let button = self.cx.debug_bounds(button).unwrap();
        click(self.cx, button.center());
        settle(self.cx);
    }

    /// What each of the comments that aren't sent says, and why it isn't saved.
    pub fn here(&mut self) -> Vec<(String, Option<String>)> {
        self.view().read_with(self.cx, |view, _| {
            let unsent = view.comments.unsent();
            let unsent = unsent.map(|comment| {
                let why = match &comment.saving {
                    Saving::Saved => None,
                    Saving::Failed(failed) => Some(failed.why.to_string()),
                    _ => Some("still saving".into()),
                };
                (comment.text(), why)
            });
            unsent.collect()
        })
    }

    /// Where each of the comments that aren't sent is on the page.
    pub fn places(&mut self) -> Vec<ReviewPlace> {
        self.view().read_with(self.cx, |view, _| {
            let unsent = view.comments.unsent();
            unsent.map(|comment| comment.thread.place.clone()).collect()
        })
    }

    pub fn read_there(&self) -> PullRequest {
        let read = self.forge.pull_request(&self.repository, self.pull.number);
        read.unwrap()
    }

    /// What each comment in the person's review on the forge says, and the lines it's on.
    pub fn there(&self) -> Vec<(String, ReviewPlace)> {
        let threads = self.read_there().threads.into_iter();
        let pending = threads.filter(|thread| {
            let on_forge = thread.comments[0].on_forge.as_ref();
            on_forge.unwrap().pending
        });
        let pending = pending.map(|thread| (thread.comments[0].text.clone(), thread.place));
        pending.collect()
    }

    pub fn texts_there(&self) -> Vec<String> {
        self.there().into_iter().map(|(text, _)| text).collect()
    }

    /// Deletes the comment that says `text`, as on the forge's own site.
    fn delete_there(&self, text: &str) {
        let threads = self.read_there().threads;
        let mut comments = threads.iter().flat_map(|thread| &thread.comments);
        let comment = comments.find(|comment| comment.text == text).unwrap();
        let id = &comment.on_forge.as_ref().unwrap().id;
        self.forge.delete_comment(id).unwrap();
    }

    /// Sends the person's review, as on the forge's own site.
    fn send_there(&self) {
        let (pull, review) = (&self.pull, NewReview::default());
        let sent = self.forge.send_review(&pull.id, &pull.head_commit, &review);
        sent.unwrap();
    }

    /// Keeps the forge from answering until what this gives is dropped.
    pub fn hold(&mut self) -> oneshot::Sender<()> {
        self.on_forge.update(self.cx, |pull, cx| pull.hold(cx))
    }

    /// What quitting would ask about.
    pub fn pages_asked_about(&mut self) -> Vec<UnsentPage> {
        let projects = self.projects.clone();
        self.cx.update(|_, cx| all_unsent(&projects, cx))
    }

    /// How many comments quitting would ask about.
    pub fn asked_about(&mut self) -> usize {
        let pages = self.pages_asked_about();
        pages.iter().map(|page| page.comments.len()).sum()
    }
}

pub(in crate::reading) fn saved(text: &str) -> (String, Option<String>) {
    (text.into(), None)
}

pub(in crate::reading) fn on_line(line: usize) -> ReviewPlace {
    let line = DiffLine::New(line);
    ReviewPlace::Lines {
        first: line,
        last: line,
    }
}

const OFFLINE: &str = "Can't reach GitHub, so this isn't saved";
const UNSURE: &str = "GitHub didn't answer, so this might not have been saved";

#[gpui::test]
fn a_comment_goes_in_the_review_and_comes_back_with_the_page(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.comment("And when?");
    let both = [saved("Which berth?"), saved("And when?")];
    assert_eq!(page.here(), both);
    assert_eq!(page.texts_there(), ["Which berth?", "And when?"]);
    assert_eq!(page.asked_about(), 0);
    page.close();
    assert_eq!(page.asked_about(), 0);
    page.open();
    assert_eq!(page.here(), both);
    assert_eq!(page.texts_there().len(), 2);
}

#[gpui::test]
fn one_that_couldn_t_be_saved_is_once_the_forge_can_be_reached(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.comment("Which berth?");
    assert_eq!(page.here(), [("Which berth?".into(), Some(OFFLINE.into()))]);
    assert_eq!(page.asked_about(), 1);
    page.cx.executor().advance_clock(SAVE_AGAIN_AFTER);
    settle(page.cx);
    assert_eq!(page.here()[0].1.as_deref(), Some(OFFLINE));
    page.forge.fail(None);
    page.cx.executor().advance_clock(SAVE_AGAIN_AFTER);
    settle(page.cx);
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.texts_there(), ["Which berth?"]);
    assert_eq!(page.asked_about(), 0);
}

#[gpui::test]
fn trying_again_or_saving_another_saves_what_couldn_t_be(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.comment("Which berth?");
    page.forge.fail(None);
    page.click("button:Try again");
    assert_eq!(page.texts_there(), ["Which berth?"]);

    page.forge.fail(Some(ForgeProblem::Offline));
    page.comment("And when?");
    page.forge.fail(None);
    page.comment("Says who?");
    let mut there = page.texts_there();
    there.sort();
    assert_eq!(there, ["And when?", "Says who?", "Which berth?"]);
}

#[gpui::test]
fn one_the_forge_took_without_an_answer_isn_t_saved_twice(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.comment("Which berth?");
    assert_eq!(page.here(), [("Which berth?".into(), Some(UNSURE.into()))]);
    page.forge.fail_writes(None);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Try again");
    let why = "Can't reach GitHub, so this might not have been saved";
    assert_eq!(page.here(), [("Which berth?".into(), Some(why.into()))]);
    page.forge.fail(None);
    page.click("button:Try again");
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.texts_there(), ["Which berth?"]);
}

#[gpui::test]
fn one_that_was_sent_from_the_forge_s_site_isn_t_saved_again(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.comment("Which berth?");
    page.forge.fail_writes(None);
    page.send_there();
    page.click("button:Try again");
    assert_eq!(page.on_github("Which berth?"), [Saved::InTheThread]);
    assert!(page.here().is_empty());

    page.comment("And when?");
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.click("button:Edit");
    page.finish("And when is that?");
    page.forge.fail_writes(None);
    page.send_there();
    page.click("button:Try again");
    assert_eq!(page.on_github("And when is that?"), [Saved::InTheThread]);
    assert!(page.here().is_empty());
}

#[gpui::test]
fn one_that_says_the_same_as_one_that_was_sent_is_saved(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.lose_writes();
    page.comment("Which berth?");
    let say_it_again = |page: &mut Shown| {
        page.forge.fail_writes(Some(WriteProblem::Unanswered));
        page.press("c");
        page.finish("Which berth?");
        page.forge.fail_writes(None);
        page.click("button:Try again");
    };
    page.send_there();
    say_it_again(&mut page);
    let two = [Saved::InTheThread, Saved::InTheUnsentReview];
    assert_eq!(page.on_github("Which berth?"), two);

    // This time the page knows that the others were sent.
    page.send_there();
    (page.on_forge)
        .update(page.cx, |pull, cx| pull.read(cx))
        .detach();
    settle(page.cx);
    say_it_again(&mut page);
    assert_eq!(page.on_github("Which berth?").len(), 3);
}

#[gpui::test]
fn two_that_say_the_same_stay_two(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.press("c");
    page.finish("Which berth?");
    page.forge.fail_writes(None);
    page.click("button:Try again");
    assert_eq!(page.here(), [saved("Which berth?"), saved("Which berth?")]);
    assert_eq!(page.there().len(), 2);
    page.click("button:Delete");
    page.click("button:Delete");
    assert!(page.there().is_empty() && page.here().is_empty());

    // The forge never got the first, so it isn't the second.
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.comment("And when?");
    page.forge.fail_writes(None);
    page.delete_there("And when?");
    page.press("c");
    page.finish("And when?");
    assert_eq!(page.here(), [saved("And when?"), saved("And when?")]);
    assert_eq!(page.there().len(), 2);
}

#[gpui::test]
fn one_that_may_be_saved_can_be_changed_or_deleted(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.comment("Which berth?");
    page.forge.fail_writes(None);
    page.click("button:Edit");
    page.finish("Which berth is this?");
    assert_eq!(page.here(), [saved("Which berth is this?")]);
    assert_eq!(page.texts_there(), ["Which berth is this?"]);

    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.comment("And when?");
    page.forge.fail_writes(None);
    page.click("button:Delete");
    assert_eq!(page.texts_there(), ["Which berth is this?"]);
    assert_eq!(page.here(), [saved("Which berth is this?")]);
}

#[gpui::test]
fn closing_the_page_while_it_saves_keeps_the_comment_once(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let slow = page.hold();
    page.comment("Which berth?");
    assert_eq!(page.here()[0].1.as_deref(), Some("still saving"));
    page.close();
    assert_eq!(page.asked_about(), 1);
    page.open();
    drop(slow);
    settle(page.cx);
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.texts_there(), ["Which berth?"]);

    let slow = page.hold();
    page.comment("And when?");
    page.close();
    drop(slow);
    settle(page.cx);
    assert_eq!(page.asked_about(), 0);
    assert_eq!(page.texts_there(), ["Which berth?", "And when?"]);
}

#[gpui::test]
fn one_kept_from_before_the_page_closed_is_saved_when_it_opens(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.comment("Which berth?");
    page.close();
    page.forge.fail(None);
    page.open();
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.texts_there(), ["Which berth?"]);

    // This time the forge has it already.
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.comment("And when?");
    page.close();
    assert_eq!(page.asked_about(), 1);
    page.forge.fail_writes(None);
    page.open();
    assert_eq!(page.texts_there(), ["Which berth?", "And when?"]);
    assert_eq!(page.here().len(), 2);
    assert_eq!(page.asked_about(), 0);
}

#[gpui::test]
fn changing_a_saved_comment_changes_the_one_on_the_forge(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    let (_, place) = page.there().remove(0);
    page.click("button:Edit");
    page.press(&secondary("a"));
    page.cx.simulate_input("Which berth is this?");
    page.click("button:Save");
    assert_eq!(
        page.there(),
        [("Which berth is this?".into(), place.clone())]
    );

    page.click("button:Edit");
    page.press("alt-down");
    page.finish("Which berth is this?");
    let there = page.there();
    assert_eq!(there.len(), 1);
    assert_ne!(there[0].1, place);
    assert_eq!(page.here(), [saved("Which berth is this?")]);

    // It's moved offline, then says something else.
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Edit");
    page.press("alt-up");
    page.finish("Which berth is this?");
    page.forge.fail(None);
    page.click("button:Edit");
    page.finish("Which berth?");
    let wider = ReviewPlace::Lines {
        first: DiffLine::New(1),
        last: DiffLine::New(2),
    };
    assert_eq!(page.there(), [("Which berth?".into(), wider)]);

    // Kept with the page, and it's still the same comment when that opens again.
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Edit");
    page.finish("Which pier is this?");
    assert_eq!(page.asked_about(), 1);
    page.close();
    page.forge.fail(None);
    page.open();
    assert_eq!(page.here(), [saved("Which pier is this?")]);
    assert_eq!(page.texts_there(), ["Which pier is this?"]);
}

#[gpui::test]
fn one_deleted_on_the_forge_is_saved_again_when_it_s_changed_here(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.delete_there("Which berth?");
    page.click("button:Edit");
    page.finish("Which berth is this?");
    assert_eq!(page.here(), [saved("Which berth is this?")]);
    assert_eq!(page.texts_there(), ["Which berth is this?"]);
}

#[gpui::test]
fn undoing_a_deletion_saves_the_comment_again(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.click("button:Delete");
    assert!(page.there().is_empty());
    page.click("button:Undo");
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.texts_there(), ["Which berth?"]);

    // The forge hasn't deleted it yet, and then can't.
    let slow = page.hold();
    page.click("button:Delete");
    page.click("button:Undo");
    page.on_forge.update(page.cx, |pull, cx| {
        pull.refuse(ForgeProblem::Offline.into(), cx);
    });
    settle(page.cx);
    assert_eq!(page.here(), [saved("Which berth?")]);
    drop(slow);
    settle(page.cx);
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.texts_there(), ["Which berth?"]);
}

#[gpui::test]
fn one_that_couldn_t_be_deleted_is_back_even_after_its_toast_went(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    let slow = page.hold();
    page.click("button:Delete");
    page.cx.executor().advance_clock(model::UNDO_FOR);
    settle(page.cx);
    assert!(page.here().is_empty());
    page.forge.fail(Some(ForgeProblem::Offline));
    drop(slow);
    settle(page.cx);
    let why = "Can't reach GitHub, so this isn't deleted";
    assert_eq!(page.here(), [("Which berth?".into(), Some(why.into()))]);
    assert_eq!(page.asked_about(), 0);
    page.forge.fail(None);
    page.click("button:Edit");
    page.press(&secondary("enter"));
    assert_eq!(page.texts_there(), ["Which berth?"]);
    page.click("button:Try again");
    assert!(page.there().is_empty() && page.here().is_empty());
}

#[gpui::test]
fn one_deleted_while_it_s_tried_again_stays_deleted(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.comment("Which berth?");
    let slow = page.hold();
    page.cx.executor().advance_clock(SAVE_AGAIN_AFTER);
    settle(page.cx);
    page.click("button:Delete");
    drop(slow);
    settle(page.cx);
    assert!(page.here().is_empty());
    page.forge.fail(None);
    page.click("button:Undo");
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.texts_there(), ["Which berth?"]);
}

#[gpui::test]
fn nothing_is_tried_again_that_can_t_go_another_way(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail_writes(Some(WriteProblem::NoPlace));
    page.comment("Which berth?");
    assert!(page.cx.debug_bounds("button:Try again").is_none());
    page.forge.fail_writes(None);
    page.cx.executor().advance_clock(SAVE_AGAIN_AFTER * 2);
    settle(page.cx);
    assert!(page.there().is_empty());
}

#[gpui::test]
fn two_windows_show_the_same_comments_and_save_each_once(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let mut other = page.beside();
    page.comment("Which berth?");
    settle(other.cx);
    assert_eq!(other.here(), [saved("Which berth?")]);
    other.press("space");
    other.click("button:Edit");
    other.finish("Which berth is this?");
    settle(page.cx);
    assert_eq!(page.here(), [saved("Which berth is this?")]);
    assert_eq!(page.texts_there(), ["Which berth is this?"]);
    page.click("button:Delete");
    settle(other.cx);
    assert!(other.here().is_empty() && page.there().is_empty());

    page.forge.fail(Some(ForgeProblem::Offline));
    page.comment("And when?");
    settle(other.cx);
    assert_eq!(other.here(), [("And when?".into(), Some(OFFLINE.into()))]);
    assert_eq!(page.asked_about(), 1);

    let ticked = |page: &mut Shown| {
        let view = page.view();
        view.read_with(page.cx, |view, _| {
            view.comments.unsent().next().unwrap().included
        })
    };
    assert!(ticked(&mut other));
    page.view().update(page.cx, |view, cx| {
        view.open_comments(crate::reading::comments::Status::Unsent, cx)
    });
    page.press("space x");
    settle(other.cx);
    assert!(!ticked(&mut page) && !ticked(&mut other));
}

#[gpui::test]
fn a_window_on_older_commits_keeps_its_lines_and_the_forge_gets_the_newest(
    cx: &mut TestAppContext,
) {
    let mut older = Shown::new(cx);
    older.forge.fail(Some(ForgeProblem::Offline));
    older.press("space down c");
    older.finish("Which berth?");
    let was = older.places();
    let ReviewPlace::Lines {
        first: DiffLine::New(line),
        ..
    } = was[0]
    else {
        panic!("it's on {was:?}");
    };
    older.forge.fail(None);
    older.pull = reading::push_everyday(&older.git, &older.forge, &older.repository, &older.pull);
    let mut newer = older.beside();
    let there = |says: &str| [(says.to_string(), on_line(line + 1))];
    assert_eq!(newer.places(), [on_line(line + 1)]);
    assert_eq!(newer.there(), there("Which berth?"));
    settle(older.cx);
    assert_eq!(older.places(), was);
    assert_eq!(older.here(), [saved("Which berth?")]);

    // Other words from the older one leave it on the newest lines.
    older.click("button:Edit");
    older.finish("Which berth is this?");
    assert_eq!(older.there(), there("Which berth is this?"));
    assert_eq!(older.here(), [saved("Which berth is this?")]);

    // The newer one knows where other lines are by now.
    older.click("button:Edit");
    older.press("alt-down");
    older.finish("Which berth is this?");
    settle(newer.cx);
    let wider = ReviewPlace::Lines {
        first: DiffLine::New(line + 1),
        last: DiffLine::New(line + 2),
    };
    let there = [("Which berth is this?".to_string(), wider)];
    assert_eq!(older.there(), there);
    settle(older.cx);
    assert_eq!(older.here(), [saved("Which berth is this?")]);

    // Without that one, nothing does, and the forge keeps what it has.
    newer.close();
    older.click("button:Edit");
    older.finish("Which berth?");
    assert_eq!(older.here(), [saved("Which berth?")]);
    older.click("button:Edit");
    older.press("alt-up");
    older.finish("Which berth?");
    let why = "There are newer commits, so this isn't saved";
    assert_eq!(older.here()[0].1.as_deref(), Some(why));
    let there = there.map(|(_, place)| ("Which berth?".to_string(), place));
    assert_eq!(older.there(), there);
}

#[gpui::test]
fn a_half_written_comment_isn_t_saved_until_it_s_added(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space c");
    page.cx.simulate_input("Which be");
    page.close();
    assert_eq!(page.asked_about(), 1);
    page.open();
    assert!(page.there().is_empty() && page.here().is_empty());
    assert_eq!(page.asked_about(), 1);
    // Leaving the page doesn't discard it.
    page.press("escape");
    page.press("c");
    page.cx.simulate_input("rth?");
    page.press(&secondary("enter"));
    assert_eq!(page.texts_there(), ["Which berth?"]);

    page.click("button:Edit");
    page.press(&secondary("a"));
    page.cx.simulate_input("Which pi");
    page.close();
    assert_eq!(page.texts_there(), ["Which berth?"]);
    assert_eq!(page.asked_about(), 1);
    page.open();
    assert!(page.here().is_empty());
    page.press("c");
    page.press("escape");
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.asked_about(), 0);

    // It takes the place of one that isn't saved either.
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Edit");
    page.finish("Which pier?");
    page.click("button:Edit");
    page.cx.simulate_input(" The west o");
    assert_eq!(page.asked_about(), 1);
    page.close();
    assert_eq!(page.asked_about(), 1);
}

#[gpui::test]
fn a_half_written_comment_whose_line_was_replaced_stays_here(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space down c");
    page.cx.simulate_input("Which be");
    page.close();
    page.projects.update(page.cx, |projects, _| {
        let mut kept = projects.kept_unsent()[0].clone();
        projects.take_unsent(&kept.on);
        let code = kept.comments[0].code.as_mut().unwrap();
        code.new = "another file\n".into();
        code.diff = "+as it was".into();
        projects.keep_unsent(kept);
    });
    page.open();
    let why = "The code it's on changed, so GitHub can't take it";
    assert_eq!(page.here(), [("Which be".into(), Some(why.into()))]);
    assert!(page.there().is_empty());
    assert_eq!(page.asked_about(), 1);
}

#[gpui::test]
fn a_comment_too_far_from_a_change_goes_on_the_whole_file(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.pick(21);
    page.press("c");
    assert!(page.cx.debug_bounds("to-file").is_none());
    page.press("alt-down");
    assert!(page.cx.debug_bounds("to-file").is_some());
    page.press("escape");
    page.pick(23);
    page.press("c");
    page.finish("Copy it?");
    let says = "Line 23 `self.leaves`\n\nCopy it?";
    assert_eq!(page.here(), [saved(says)]);
    assert_eq!(page.there(), [(says.to_string(), ReviewPlace::File)]);

    // From here on it's one on the file like any other.
    page.go_to_comment();
    page.click("button:Edit");
    page.press("down down down down");
    page.cx.simulate_input(" Or not.");
    page.press(&secondary("enter"));
    let says = format!("{says} Or not.");
    assert_eq!(page.here(), [saved(&says)]);
    assert_eq!(page.there(), [(says.clone(), ReviewPlace::File)]);
    page.click("button:Edit");
    page.cx.simulate_input("Gone");
    page.press("escape");
    page.click("button:Undo");
    page.press("escape");
    page.click("button:Delete");
    assert!(page.there().is_empty());
    page.click("button:Undo");
    assert_eq!(page.there(), [(says, ReviewPlace::File)]);
}

#[gpui::test]
fn a_comment_moved_too_far_from_a_change_moves_to_the_file(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.pick(21);
    page.press("c");
    page.finish("Copy it?");
    assert_eq!(page.there(), [("Copy it?".into(), on_line(20))]);
    page.click("button:Edit");
    page.press("alt-down");
    page.finish("Copy it?");
    let says = "Lines 21-22\n\n```rs\nimpl Arrival {\n    pub fn leaves(&self) -> Minutes {\n\
                ```\n\nCopy it?";
    assert_eq!(page.here(), [saved(says)]);
    assert_eq!(page.there(), [(says.into(), ReviewPlace::File)]);
}

#[gpui::test]
fn a_half_written_comment_too_far_from_a_change_comes_back_on_its_line(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.pick(23);
    page.press("c");
    page.cx.simulate_input("Copy i");
    page.close();
    page.open();
    let line = DiffLine::New(22);
    let written = page.view().read_with(page.cx, |view, cx| view.written(cx));
    assert_eq!(written, Some(("Copy i".into(), (line, line))));
    page.press("c");
    page.cx.simulate_input("t?");
    page.press(&secondary("enter"));
    assert_eq!(page.texts_there(), ["Line 23 `self.leaves`\n\nCopy it?"]);

    page.click("button:Edit");
    page.finish("All of it");
    page.click("button:Edit");
    page.finish("All of i");
    page.click("button:Edit");
    page.cx.simulate_input("t");
    page.close();
    page.open();
    page.press("c");
    page.press(&secondary("enter"));
    assert_eq!(page.there().len(), 1);
    assert_eq!(page.there()[0].1, ReviewPlace::File);
}

#[gpui::test]
fn a_comment_the_forge_has_no_place_for_can_go_on_the_file(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail_writes(Some(WriteProblem::NoPlace));
    page.pick(21);
    page.press("c");
    page.finish("Copy it?");
    assert!(page.here()[0].1.is_some() && page.there().is_empty());
    page.forge.fail_writes(None);
    page.click("button:Add to the file");
    let says = "Line 21 `impl Arrival {`\n\nCopy it?";
    assert_eq!(page.here(), [saved(says)]);
    assert_eq!(page.there(), [(says.into(), ReviewPlace::File)]);
}

#[gpui::test]
fn windows_on_different_commits_share_what_s_on_a_file(cx: &mut TestAppContext) {
    let mut older = Shown::new(cx);
    older.pull = reading::push_everyday(&older.git, &older.forge, &older.repository, &older.pull);
    (older.on_forge)
        .update(older.cx, |pull, cx| pull.read(cx))
        .detach();
    settle(older.cx);
    older.pick(23);
    older.press("c");
    older.finish("Copy it?");
    let says = "Line 23 `self.leaves`\n\nCopy it?";
    assert_eq!(older.here(), [saved(says)]);
    assert_eq!(older.there(), [(says.into(), ReviewPlace::File)]);

    let mut newer = older.beside();
    assert_eq!(newer.here(), [saved(says)]);
    newer.go_to_comment();
    newer.click("button:Edit");
    newer.finish("Copy it.");
    settle(older.cx);
    assert_eq!(older.here(), [saved("Copy it.")]);
}

#[gpui::test]
fn a_comment_added_above_in_another_window_leaves_the_page_where_it_was(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let mut other = page.beside();
    (page.view()).update_in(page.cx, |view, window, cx| view.go_to_file(5, window, cx));
    settle(page.cx);
    let (row, top, past) = page.at_top();
    other.comment("Which berth?");
    settle(page.cx);
    assert_eq!(page.at_top(), (row + 1, top, past));
}

#[gpui::test]
fn a_comment_added_above_mid_glide_leaves_where_it_lands(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let mut other = page.beside();
    let go_to_file = |page: &mut Shown, file| {
        (page.view()).update_in(page.cx, |view, window, cx| {
            view.go_to_file(file, window, cx)
        });
    };
    go_to_file(&mut page, 6);
    settle(page.cx);
    let (row, landing, past) = page.at_top();
    go_to_file(&mut page, 5);
    settle(page.cx);

    other.press("space c");
    other.cx.simulate_input("Which berth?");
    go_to_file(&mut page, 6);
    run_frames(page.cx, GLIDE / 3);
    page.view().update_in(page.cx, |view, window, cx| {
        view.lay_out_in_place();
        // The glide moves the page once more before the page is measured.
        cx.background_executor().advance_clock(GLIDE / 10);
        window.simulate_next_frame(cx);
    });
    other.cx.simulate_keystrokes(&secondary("enter"));
    let gliding = |view: &ReadingView, _: &_| view.scroll.is_gliding();
    assert!(page.view().read_with(page.cx, gliding));
    settle(page.cx);
    assert_eq!(page.at_top(), (row + 1, landing, past));
}
