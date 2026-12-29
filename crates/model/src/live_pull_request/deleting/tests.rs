use gpui::TestAppContext;

use super::*;
use crate::{
    EarlierTextArrived, ForgeBackend as _, ForgeProblem, NewReview, WriteProblem,
    live_pull_request::replying::tests::{REPLY, Replying, Saved},
};

const CHANGED: &str = "Then it's covered. Thanks.";

/// A pull request with a reply in the person's review, which has nothing else in it.
fn with_waiting_reply(cx: &mut TestAppContext) -> Replying<'_> {
    let mut page = Replying::new(cx);
    let comment = page.start_review();
    page.write(REPLY);
    page.send();
    page.update(|pull, _, cx| pull.delete(comment, cx));
    page
}

impl Replying<'_> {
    fn waiting_reply(&mut self) -> ForgeId {
        self.update(|pull, _, _| pull.waiting_replies().next().unwrap().id.clone())
    }

    fn delete(&mut self) -> DraftReply {
        let id = self.waiting_reply();
        self.update(|pull, thread, cx| pull.delete_reply(thread, &id, cx).unwrap())
    }

    fn change(&mut self) {
        let id = self.waiting_reply();
        self.update(|pull, thread, cx| {
            let draft = pull.change_reply(thread, &id).unwrap();
            pull.put_reply_back(draft, cx);
        });
        self.write(CHANGED);
    }

    fn read(&mut self) {
        self.update(|pull, _, cx| pull.read(cx)).detach();
        self.cx.run_until_parked();
    }

    fn send_review(&mut self) {
        self.update(|pull, _, cx| pull.send_review(pull.head().to_string(), cx));
    }

    fn send_review_from_githubs_site(&mut self) {
        let pull = self.update(|pull, _, _| pull.known().pull().clone());
        let review = NewReview::default();
        (self.forge.send_review(&pull.id, &pull.head_commit, &review)).unwrap();
    }
}

#[gpui::test]
fn a_reply_that_couldnt_be_changed_stays_as_it_was(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.change();
    page.forge.fail(Some(ForgeProblem::Offline));
    page.send();
    assert_eq!(page.draft().unwrap().0, CHANGED);
    assert_eq!((page.times_shown(REPLY), page.times_shown(CHANGED)), (1, 0));
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    page.send();
    assert_eq!(page.draft(), None);
    assert_eq!((page.times_shown(REPLY), page.times_shown(CHANGED)), (0, 1));
    assert_eq!(page.on_github(CHANGED), [Saved::InTheUnsentReview]);
}

#[gpui::test]
fn a_change_that_arrived_without_an_answer_isnt_made_a_second_reply(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.change();
    page.lose_answers();
    page.send();
    assert_eq!(page.draft().unwrap().0, CHANGED);
    page.reconnect();
    // The person changes the text once more before trying again.
    page.write("Thanks.");
    page.send();
    assert_eq!(page.draft(), None);
    assert!(page.on_github(REPLY).is_empty() && page.on_github(CHANGED).is_empty());
    assert_eq!(page.on_github("Thanks."), [Saved::InTheUnsentReview]);
    assert_eq!(page.times_shown("Thanks."), 1);
}

#[gpui::test]
fn a_reply_that_everyone_can_see_isnt_changed(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.change();
    page.send_review_from_githubs_site();
    page.read();
    page.send();
    let why = EarlierTextArrived.to_string();
    assert_eq!(page.draft(), Some((CHANGED.into(), Some(why))));
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
    assert!(page.on_github(CHANGED).is_empty());
}

#[gpui::test]
fn undoing_a_deletion_puts_the_reply_back_in_the_review(cx: &mut TestAppContext) {
    for deleted_on_github in [false, true] {
        let mut page = with_waiting_reply(cx);
        let slow = page.update(|pull, _, cx| pull.hold(cx));
        let draft = page.delete();
        let slow = (!deleted_on_github).then_some(slow);
        page.cx.run_until_parked();
        assert_eq!(page.on_github(REPLY).is_empty(), deleted_on_github);
        page.update(|pull, _, cx| pull.undo_deleting_reply(draft, cx));
        drop(slow);
        page.cx.run_until_parked();
        assert_eq!(page.draft(), None);
        assert_eq!(page.times_shown(REPLY), 1);
        assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    }
}

#[gpui::test]
fn the_review_isnt_sent_with_a_reply_that_couldnt_be_deleted(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.lose_writes();
    page.delete();
    page.reconnect();
    page.send_review();
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    page.update(|pull, _, cx| pull.try_failed_again(cx));
    assert!(page.on_github(REPLY).is_empty());
}

#[gpui::test]
fn a_reply_that_couldnt_be_deleted_and_was_changed_instead_stays(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.delete();
    page.reconnect();
    page.change();
    page.send();
    page.update(|pull, _, cx| pull.try_failed_again(cx));
    assert_eq!(page.on_github(CHANGED), [Saved::InTheUnsentReview]);
}
