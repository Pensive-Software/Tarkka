use components::SENT_FOR;
use gpui::TestAppContext;
use model::{ForgeProblem, PullRequest, ReviewPlace, WriteProblem};

use super::{Comment, CommentId, ReadingView, Status};
use crate::{
    reading::{
        commented_place,
        saving::{Saving, tests::Shown},
        tests::{scrolled, settle, wheel},
    },
    test_support::{px, secondary},
};

pub const REPLY: &str = "Then it's covered.";
const NOT_RESOLVED: &str = "Can't reach GitHub, so this isn't resolved";

/// Where a reply is on GitHub.
#[derive(Debug, PartialEq)]
pub enum Saved {
    InTheThread,
    InTheUnsentReview,
}

impl Shown<'_> {
    /// Starts a review, by adding a comment to it.
    pub fn start_review(&mut self, text: &str) -> CommentId {
        self.comment(text);
        let first = |view: &ReadingView, _: &_| view.comments.unsent().next().unwrap().id;
        self.view().read_with(self.cx, first)
    }

    pub fn delete(&mut self, id: CommentId) {
        let view = self.view();
        view.update(self.cx, |view, cx| view.delete_comment(id, cx));
        settle(self.cx);
    }

    /// Opens the thread's reply box and types `text` in it.
    pub fn write_reply(&mut self, id: CommentId, text: &str) {
        self.point_at(id);
        self.click("button:Reply");
        self.cx.simulate_input(text);
        settle(self.cx);
    }

    /// The text in the thread's reply box, and the reason it shows for not being sent.
    pub fn in_box(&mut self, id: CommentId) -> Option<(String, Option<String>)> {
        self.view().read_with(self.cx, |view, cx| {
            let comment = view.comments.get(id).unwrap();
            let text = view
                .replying
                .box_on(comment)?
                .input
                .read(cx)
                .text()
                .to_string();
            let why = view.reply_problem(comment, cx);
            Some((text, why.map(|why| why.to_string())))
        })
    }

    /// The text of the last comment that the page shows in the thread.
    pub fn last_comment(&mut self, id: CommentId) -> String {
        self.view().read_with(self.cx, |view, _| {
            let comments = &view.comments.get(id).unwrap().thread.comments;
            comments.last().unwrap().text.clone()
        })
    }

    /// Whether the thread says that a reply of the person's was just sent.
    fn says_sent(&mut self, id: CommentId) -> bool {
        self.view().read_with(self.cx, |view, _| {
            let comment = view.comments.get(id).unwrap();
            matches!(comment.saving, Saving::ReplySent { .. })
        })
    }

    /// Where GitHub has each reply that says `text`.
    pub fn on_github(&self, text: &str) -> Vec<Saved> {
        self.forge.fail(None);
        self.forge.fail_reads(None);
        let threads = self.read_there().threads.into_iter();
        let comments = threads.flat_map(|thread| thread.comments);
        let said = comments.filter(|comment| comment.text == text);
        said.map(|comment| match comment.on_forge.unwrap().pending {
            true => Saved::InTheUnsentReview,
            false => Saved::InTheThread,
        })
        .collect()
    }
}

#[gpui::test]
fn without_a_review_a_reply_shows_at_once_and_is_sent_right_away(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    let slow = page.hold();
    assert!(page.cx.debug_bounds("button:Reply now").is_some());
    page.point_at(id);
    assert!(page.cx.debug_bounds("button:Resolve").is_none());
    page.press(&secondary("enter"));
    assert_eq!(page.in_box(id), None);
    assert_eq!(page.last_comment(id), REPLY);
    assert!(page.on_github(REPLY).is_empty());
    // Another reply can't be started while the first is being sent.
    let can_reply = |view: &ReadingView, _: &_| view.comments.get(id).unwrap().can_reply();
    assert!(!page.view().read_with(page.cx, can_reply));
    drop(slow);
    settle(page.cx);
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
    assert!(page.says_sent(id));
    page.write_reply(id, "And thanks.");
    page.click("button:Reply now");
    assert!(page.says_sent(id));
    page.cx.executor().advance_clock(SENT_FOR);
    settle(page.cx);
    assert!(!page.says_sent(id));
    assert_eq!(page.on_github("And thanks."), [Saved::InTheThread]);
}

#[gpui::test]
fn a_reply_written_during_a_review_is_sent_with_the_review(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let comment = page.start_review("Which berth?");
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    page.click("button:Add reply");
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    assert!(!page.says_sent(id));
    assert!(page.cx.debug_bounds("button:Review 2").is_some());

    // With the comment deleted, the review still has the reply to send.
    page.delete(comment);
    assert!(page.cx.debug_bounds("button:Review 1").is_some());
    page.write_reply(id, "And thanks.");
    page.click("button:Add reply");
    assert_eq!(page.on_github("And thanks."), [Saved::InTheUnsentReview]);
    page.press("r");
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.press(&secondary("enter"));
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
    assert!(page.cx.debug_bounds("review-form").is_none());
}

#[gpui::test]
fn a_reply_that_couldn_t_be_sent_is_back_in_its_box(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Reply now");
    let why = "Can't reach GitHub, so this isn't sent";
    assert_eq!(page.in_box(id), Some((REPLY.into(), Some(why.into()))));
    assert_ne!(page.last_comment(id), REPLY);
    assert!(page.on_github(REPLY).is_empty());
    page.click("button:Reply now");
    assert_eq!(page.in_box(id), None);
    assert_eq!(page.last_comment(id), REPLY);
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);

    // The thread doesn't say that a reply was sent when only an earlier one was.
    page.write_reply(id, "And thanks.");
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Reply now");
    assert!(!page.says_sent(id));
}

/// The page, with a thread on it that couldn't be resolved.
fn with_failed_resolve(cx: &mut TestAppContext) -> (Shown<'_>, CommentId) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.forge.fail(Some(ForgeProblem::Offline));
    page.point_at(id);
    page.click("button:Resolve");
    page.forge.fail(None);
    assert_eq!(page.problem(id).as_deref(), Some(NOT_RESOLVED));
    (page, id)
}

#[gpui::test]
fn a_reply_after_a_failed_resolve_says_that_it_was_sent(cx: &mut TestAppContext) {
    let (mut page, id) = with_failed_resolve(cx);
    page.write_reply(id, REPLY);
    page.press(&secondary("enter"));
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
    assert!(page.says_sent(id));
    assert_eq!(page.problem(id).as_deref(), Some(NOT_RESOLVED));
}

#[gpui::test]
fn a_reply_that_fails_after_a_failed_resolve_says_why(cx: &mut TestAppContext) {
    let (mut page, id) = with_failed_resolve(cx);
    page.write_reply(id, REPLY);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.press(&secondary("enter"));
    let why = "Can't reach GitHub, so this isn't sent";
    assert_eq!(page.problem(id).as_deref(), Some(why));
}

#[gpui::test]
fn a_reply_stays_until_it_s_sent_or_discarded(cx: &mut TestAppContext) {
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
fn the_reply_button_on_a_closed_thread_shows_its_box_again(cx: &mut TestAppContext) {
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
fn a_reply_discarded_in_another_window_leaves_the_keys_to_the_page(cx: &mut TestAppContext) {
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
fn a_thread_on_old_code_can_be_replied_to_in_the_list(cx: &mut TestAppContext) {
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
    // Escape closes the reply box, and leaves the list open.
    assert!(page.cx.debug_bounds("reply-box").is_none());
    assert!(
        page.view()
            .read_with(page.cx, |view, _| view.comment_list.is_open())
    );
    page.click("button:Undo");
    page.press(&secondary("enter"));
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
    assert_eq!(page.last_comment(id), REPLY);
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

#[gpui::test]
fn the_wheel_scrolls_the_page_with_the_pointer_on_a_reply_box(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.write_reply(id, REPLY);
    let view = page.view();
    let before = scrolled(&view, page.cx);
    let reply_box = page.cx.debug_bounds("reply-box").unwrap();
    wheel(page.cx, reply_box.center());
    assert_eq!(scrolled(&view, page.cx), before + px(10.));
}
