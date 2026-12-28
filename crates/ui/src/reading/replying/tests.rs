use gpui::TestAppContext;
use model::{ForgeProblem, PullRequest, ReviewPlace, WriteProblem};

use super::{Comment, CommentId, ReadingView, Status};
use crate::{
    reading::{commented_place, saving::tests::Shown, tests::settle},
    test_support::secondary,
};

const REPLY: &str = "Then it's covered.";

impl Shown<'_> {
    /// Adds one that isn't sent.
    fn comment_here(&mut self, text: &str) -> CommentId {
        self.comment(text);
        let first = |view: &ReadingView, _: &_| view.comments.unsent().next().unwrap().id;
        self.view().read_with(self.cx, first)
    }

    fn delete(&mut self, id: CommentId) {
        let view = self.view();
        view.update(self.cx, |view, cx| view.delete_comment(id, cx));
        settle(self.cx);
    }

    /// Opens the box on the thread, and types `text` in it.
    fn write_reply(&mut self, id: CommentId, text: &str) {
        self.point_at(id);
        self.click("button:Reply");
        self.cx.simulate_input(text);
        settle(self.cx);
    }

    /// What's in the box, and what the thread says went wrong.
    fn in_box(&mut self, id: CommentId) -> Option<(String, Option<String>)> {
        self.view().read_with(self.cx, |view, cx| {
            let comment = view.comments.get(id).unwrap();
            let text = view.replying.on(comment)?.input.read(cx).text().to_string();
            let why = view.reply_problem(comment, cx);
            Some((text, why.map(|why| why.to_string())))
        })
    }

    /// The last thing said in the thread here.
    fn last_here(&mut self, id: CommentId) -> String {
        self.view().read_with(self.cx, |view, _| {
            let comments = &view.comments.get(id).unwrap().thread.comments;
            comments.last().unwrap().text.clone()
        })
    }

    /// Whether each reply on the forge that says `text` waits for a review.
    fn replies_there(&self, text: &str) -> Vec<bool> {
        self.forge.fail(None);
        self.forge.fail_reads(None);
        let threads = self.read_there().threads.into_iter();
        let comments = threads.flat_map(|thread| thread.comments);
        let said = comments.filter(|comment| comment.text == text);
        said.map(|comment| comment.on_forge.unwrap().pending)
            .collect()
    }
}

#[gpui::test]
fn with_nothing_unsent_a_reply_shows_and_goes_out_at_once(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    let slow = page.hold();
    assert!(page.cx.debug_bounds("button:Reply now").is_some());
    page.point_at(id);
    assert!(page.cx.debug_bounds("button:Resolve").is_none());
    page.press(&secondary("enter"));
    assert_eq!(page.in_box(id), None);
    assert_eq!(page.last_here(id), REPLY);
    assert!(page.replies_there(REPLY).is_empty());
    // Another waits until this one is there.
    let can_reply = |view: &ReadingView, _: &_| view.comments.get(id).unwrap().can_reply();
    assert!(!page.view().read_with(page.cx, can_reply));
    drop(slow);
    settle(page.cx);
    assert_eq!(page.replies_there(REPLY), [false]);
    page.write_reply(id, "And thanks.");
    page.click("button:Reply now");
    assert_eq!(page.replies_there("And thanks."), [false]);
}

#[gpui::test]
fn with_a_review_started_it_goes_out_with_that(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let comment = page.comment_here("Which berth?");
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    page.click("button:Add reply");
    assert_eq!(page.replies_there(REPLY), [true]);
    assert!(page.cx.debug_bounds("button:Review 2").is_some());

    // On its own it's still something to send.
    page.delete(comment);
    assert!(page.cx.debug_bounds("button:Review 1").is_some());
    page.write_reply(id, "And thanks.");
    page.click("button:Add reply");
    assert_eq!(page.replies_there("And thanks."), [true]);
    page.press("r");
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.press(&secondary("enter"));
    assert_eq!(page.replies_there(REPLY), [false]);
    assert!(page.cx.debug_bounds("review-form").is_none());
}

#[gpui::test]
fn one_that_couldn_t_be_sent_is_back_in_its_box(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Reply now");
    let why = "Can't reach GitHub, so this isn't sent";
    assert_eq!(page.in_box(id), Some((REPLY.into(), Some(why.into()))));
    assert_ne!(page.last_here(id), REPLY);
    assert!(page.replies_there(REPLY).is_empty());
    page.click("button:Reply now");
    assert_eq!(page.in_box(id), None);
    assert_eq!(page.last_here(id), REPLY);
    assert_eq!(page.replies_there(REPLY), [false]);
}

#[gpui::test]
fn what_s_written_stays_until_it_s_given_up(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    page.press("escape");
    assert_eq!(page.in_box(id), None);
    assert!(page.pages_asked_about().is_empty());
    page.click("button:Undo");
    let written = Some((REPLY.to_string(), None));
    assert_eq!(page.in_box(id), written);

    page.close();
    let pages = page.pages_asked_about();
    let [comment] = &pages[0].comments[..] else {
        panic!("it asks about {pages:?}");
    };
    assert_eq!(comment.thread.comments[0].text, REPLY);
    assert_eq!(commented_place(comment), "hold_event.rs:6");
    page.open();
    let thread = page.view().read_with(page.cx, |view, _| {
        let mut threads = view.comments.threads();
        threads
            .find(|comment| comment.state.is_open() && !comment.is_on_file())
            .map(|comment| comment.id)
    });
    assert_eq!(page.in_box(thread.unwrap()), written);
}

#[gpui::test]
fn on_a_closed_thread_the_button_brings_the_box_back(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    page.view()
        .update(page.cx, |view, cx| view.toggle_thread(id, cx));
    settle(page.cx);
    assert!(page.cx.debug_bounds("reply-box").is_none());
    page.write_reply(id, " Thanks.");
    let written = format!("{REPLY} Thanks.");
    assert_eq!(page.in_box(id), Some((written, None)));
    assert!(page.cx.debug_bounds("reply-box").is_some());
}

#[gpui::test]
fn one_given_up_in_another_window_leaves_the_keys_to_the_page(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    let mut other = page.beside();
    let thread = other.open_thread();
    let view = other.view();
    view.update_in(other.cx, |view, window, cx| {
        view.cancel_reply(thread, window, cx)
    });
    settle(page.cx);
    assert_eq!(page.in_box(id), None);
    page.press("r");
    assert!(page.cx.debug_bounds("review-form").is_some());
}

#[gpui::test]
fn one_on_old_code_can_be_written_in_the_list(cx: &mut TestAppContext) {
    let with = |full: &mut PullRequest| {
        full.threads.retain(|thread| !thread.resolved);
        full.threads[0].place = ReviewPlace::Outdated("+fn old() {}".into());
    };
    let mut page = Shown::with(with, cx);
    let id = page.view().update_in(page.cx, |view, window, cx| {
        let is_old = |it: &&Comment| matches!(it.thread.place, ReviewPlace::Outdated(_));
        let id = view.comments.unresolved().find(is_old).unwrap().id;
        view.open_comments(Status::OnForge, cx);
        view.choose_comment(Some(id), window, cx);
        id
    });
    settle(page.cx);
    page.press("a");
    page.cx.simulate_input(REPLY);
    page.press("escape");
    // Only the box closes.
    assert!(page.cx.debug_bounds("reply-box").is_none());
    assert!(
        page.view()
            .read_with(page.cx, |view, _| view.comment_list.is_open())
    );
    page.click("button:Undo");
    page.press(&secondary("enter"));
    assert_eq!(page.replies_there(REPLY), [false]);
    assert_eq!(page.last_here(id), REPLY);
}

#[gpui::test]
fn someone_who_may_not_reply_isn_t_offered_to(cx: &mut TestAppContext) {
    let not_allowed = |full: &mut PullRequest| {
        let threads = full.threads.iter_mut();
        for on_forge in threads.filter_map(|thread| thread.on_forge.as_mut()) {
            on_forge.can_reply = false;
        }
    };
    let mut page = Shown::with(not_allowed, cx);
    let id = page.open_thread();
    page.point_at(id);
    assert!(page.cx.debug_bounds("button:Reply").is_none());
}
