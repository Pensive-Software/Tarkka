use gpui::TestAppContext;
use model::ForgeProblem;

use crate::{
    reading::{
        comments::CommentId,
        replying::tests::{REPLY, Saved},
        saving::tests::Shown,
        tests::settle,
    },
    test_support::secondary,
};

/// A pull request with a reply in the person's review, which has nothing else in it.
fn with_waiting_reply(cx: &mut TestAppContext) -> (Shown<'_>, CommentId) {
    let mut page = Shown::new(cx);
    let comment = page.start_review("Which berth?");
    let thread = page.open_thread();
    page.write_reply(thread, REPLY);
    page.click("button:Add reply");
    page.delete(comment);
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    (page, thread)
}

#[gpui::test]
fn undoing_a_deletion_keeps_what_was_written_since(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.click("button:Delete");
    assert!(page.on_github(REPLY).is_empty());
    page.write_reply(thread, "And thanks.");
    page.click("button:Undo");
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    assert!(page.on_github("And thanks.").is_empty());
    page.click("button:Undo");
    assert_eq!(page.in_box(thread), Some(("And thanks.".into(), None)));
}

#[gpui::test]
fn undoing_a_deletion_doesn_t_stop_a_reply_that_s_being_sent(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.click("button:Delete");
    page.write_reply(thread, "And thanks.");
    let slow = page.hold();
    page.click("button:Reply now");
    page.click("button:Undo");
    drop(slow);
    settle(page.cx);
    assert_eq!(page.on_github("And thanks."), [Saved::InTheThread]);
    page.click("button:Undo");
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
}

#[gpui::test]
fn a_reply_that_couldn_t_be_deleted_is_back_with_the_reason(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.click("button:Delete");
    assert_eq!(page.last_comment(thread), REPLY);
    // Only the comment that was deleted first can be brought back.
    assert_eq!(
        page.view().read_with(page.cx, |view, _| view.dropped.len()),
        1
    );
    let why = page.view().read_with(page.cx, |view, cx| {
        view.reply_problem(view.comments.get(thread).unwrap(), cx)
    });
    assert_eq!(why.unwrap(), "Can't reach GitHub, so this isn't deleted");
}

#[gpui::test]
fn the_review_waits_until_a_reply_is_changed(cx: &mut TestAppContext) {
    let (mut page, thread) = with_waiting_reply(cx);
    page.click("button:Edit");
    page.cx.simulate_input(" Thanks.");
    let changed = format!("{REPLY} Thanks.");
    page.click("button:Submit review 1");
    page.press(&secondary("enter"));
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    page.click("button:Go to it");
    assert_eq!(page.in_box(thread), Some((changed.clone(), None)));
    page.click("button:Save");
    assert_eq!(page.in_box(thread), None);
    assert!(page.on_github(REPLY).is_empty());
    assert_eq!(page.on_github(&changed), [Saved::InTheUnsentReview]);
}
