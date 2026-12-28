use gpui::TestAppContext;
use model::{ForgeId, ForgeProblem, PullRequest, ReviewPlace, ReviewThread};

use crate::{
    reading::{comments::CommentId, replying::tests::Saved, saving::tests::Shown, tests::settle},
    test_support::secondary,
};

const REPLY: &str = "Then it's covered.";
const CHANGED: &str = "Then it's covered. Thanks.";

/// Adds a reply to the first thread on lines of code. The reply is in the person's unsent review.
fn add_waiting_reply(full: &mut PullRequest) {
    let mut threads = full.threads.iter_mut();
    let is_first = |thread: &&mut ReviewThread| {
        thread.path.ends_with("hold_event.rs") && thread.place != ReviewPlace::File
    };
    let thread = threads.find(is_first).unwrap();
    let mut reply = thread.comments[0].clone();
    (reply.author, reply.text) = (full.me.to_string(), REPLY.into());
    let on_forge = reply.on_forge.as_mut().unwrap();
    on_forge.id = ForgeId("waiting".into());
    on_forge.pending = true;
    thread.comments.push(reply);
}

/// The page with the thread open that has the reply.
fn with_waiting_reply(cx: &mut TestAppContext) -> (Shown<'_>, CommentId) {
    let mut page = Shown::with(add_waiting_reply, cx);
    let thread = page.open_thread();
    assert_eq!(page.last_comment(thread), REPLY);
    (page, thread)
}

#[gpui::test]
fn a_waiting_reply_can_be_changed(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.click("button:Edit");
    assert_eq!(page.in_box(thread), Some((REPLY.into(), None)));
    assert_ne!(page.last_comment(thread), REPLY);
    let slow = page.hold();
    page.cx.simulate_input(" Thanks.");
    page.press(&secondary("enter"));
    // The box closes before GitHub answers, and the thread shows the new text.
    assert_eq!(page.in_box(thread), None);
    assert_eq!(page.last_comment(thread), CHANGED);
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    drop(slow);
    settle(page.cx);
    assert_eq!(page.on_github(CHANGED), [Saved::InTheUnsentReview]);
    assert!(page.on_github(REPLY).is_empty());
}

#[gpui::test]
fn discarding_a_change_brings_the_reply_back_and_can_be_undone(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.click("button:Edit");
    page.press("escape");
    assert_eq!(page.last_comment(thread), REPLY);
    assert!(page.cx.debug_bounds("button:Undo").is_none());

    page.click("button:Edit");
    page.cx.simulate_input(" Thanks.");
    page.press("escape");
    assert_eq!(page.last_comment(thread), REPLY);
    page.click("button:Undo");
    assert_eq!(page.in_box(thread), Some((CHANGED.into(), None)));
    page.press(&secondary("enter"));
    assert_eq!(page.on_github(CHANGED), [Saved::InTheUnsentReview]);
    assert!(page.on_github(REPLY).is_empty());
}

#[gpui::test]
fn the_review_waits_for_a_reply_that_s_being_changed(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.click("button:Edit");
    page.cx.simulate_input(" Thanks.");
    page.click("button:Review 1");
    page.press(&secondary("enter"));
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    page.click("button:Go to it");
    page.press(&secondary("enter"));
    assert_eq!(page.in_box(thread), None);
    page.press("r");
    page.press(&secondary("enter"));
    assert_eq!(page.on_github(CHANGED), [Saved::InTheThread]);
}

#[gpui::test]
fn deleting_a_waiting_reply_can_be_undone(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.click("button:Delete");
    assert_ne!(page.last_comment(thread), REPLY);
    assert!(page.on_github(REPLY).is_empty());
    page.click("button:Undo");
    assert_eq!(page.last_comment(thread), REPLY);
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
}

#[gpui::test]
fn a_reply_that_couldn_t_be_deleted_is_back_with_the_reason(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Delete");
    assert_eq!(page.last_comment(thread), REPLY);
    let problem = page.view().read_with(page.cx, |view, cx| {
        view.thread_problem(view.comments.get(thread).unwrap(), cx)
    });
    let why = "Can't reach GitHub, so this isn't deleted";
    assert_eq!(problem.as_deref(), Some(why));
    assert!(page.cx.debug_bounds("thread-problem").is_some());
    assert!(page.cx.debug_bounds("button:Undo").is_none());
    page.forge.fail(None);
    page.click("button:Try again");
    assert_ne!(page.last_comment(thread), REPLY);
    assert!(page.on_github(REPLY).is_empty());
}

#[gpui::test]
fn the_review_form_counts_a_reply_that_couldn_t_be_deleted_as_a_reply(cx: &mut TestAppContext) {
    let (mut page, _) = with_waiting_reply(cx);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Delete");
    page.press("r");
    let unsaved = "review-line:1 reply isn't saved on GitHub yet";
    assert!(page.cx.debug_bounds(unsaved).is_some());
}
