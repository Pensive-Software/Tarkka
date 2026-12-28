use gpui::TestAppContext;

use super::*;
use crate::{
    ForgeBackend as _, ForgeProblem, NewReview, WriteProblem,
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
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    page
}

/// What went wrong with saving or deleting the reply.
#[derive(Debug, PartialEq)]
struct Problem {
    deleting: bool,
    unsure: bool,
}

impl Replying<'_> {
    fn waiting_id(&mut self) -> PendingId {
        self.update(|pull, _, _| pull.waiting_replies().next().unwrap().id)
    }

    fn edit(&mut self) {
        let id = self.waiting_id();
        self.update(|pull, _, cx| pull.edit_waiting_reply(id, cx));
    }

    fn delete(&mut self) -> (PendingId, UnsentComment) {
        let id = self.waiting_id();
        let unsent = self.update(|pull, _, _| pull.find(id).unwrap().unsent.clone());
        self.update(|pull, _, cx| pull.delete(id, cx));
        (id, unsent)
    }

    fn problem(&mut self) -> Option<Problem> {
        self.update(|pull, _, _| {
            let failed = pull.waiting_replies().next()?.failed.as_ref()?;
            Some(Problem {
                deleting: failed.deleting,
                unsure: failed.unsure,
            })
        })
    }

    fn try_again(&mut self) {
        self.reconnect();
        self.update(|pull, _, cx| pull.try_failed_again(cx));
    }

    fn send_review(&mut self) {
        self.update(|pull, _, cx| pull.send_review(pull.head().to_string(), cx));
    }

    fn read(&mut self) {
        let read = self.update(|pull, _, cx| pull.read(cx));
        read.detach();
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn a_change_that_github_didnt_answer_is_checked_before_its_sent_again(cx: &mut TestAppContext) {
    // Whether the change reached GitHub or got lost, the reply ends up there once.
    for lost in [false, true] {
        let mut page = with_waiting_reply(cx);
        page.edit();
        page.write(CHANGED);
        page.lose_answers();
        if lost {
            page.forge.lose_writes();
        }
        page.send();
        let unsure = Problem {
            deleting: false,
            unsure: true,
        };
        assert_eq!(page.problem(), Some(unsure));
        assert_eq!(page.times_shown(CHANGED), 1);
        page.try_again();
        assert_eq!(page.problem(), None);
        assert_eq!(page.times_shown(CHANGED), 1);
        assert_eq!(page.on_github(CHANGED), [Saved::InTheUnsentReview]);
        assert!(page.on_github(REPLY).is_empty());
    }
}

#[gpui::test]
fn a_reply_shows_until_github_says_its_deleted(cx: &mut TestAppContext) {
    for lost in [false, true] {
        let mut page = with_waiting_reply(cx);
        page.lose_answers();
        if lost {
            page.forge.lose_writes();
        }
        page.delete();
        let unsure = Problem {
            deleting: true,
            unsure: true,
        };
        assert_eq!(page.problem(), Some(unsure));
        assert_eq!(page.times_shown(REPLY), 1);
        page.try_again();
        assert_eq!(page.times_shown(REPLY), 0);
        assert!(page.on_github(REPLY).is_empty());
    }
}

#[gpui::test]
fn undoing_a_deletion_leaves_one_reply(cx: &mut TestAppContext) {
    // The deletion is undone before GitHub hears of it, and then after.
    for undone_first in [true, false] {
        let mut page = with_waiting_reply(cx);
        let slow = page.update(|pull, _, cx| pull.hold(cx));
        let (id, unsent) = page.delete();
        assert_eq!(page.times_shown(REPLY), 0);
        let slow = undone_first.then_some(slow);
        page.cx.run_until_parked();
        page.update(|pull, _, cx| pull.put(Some(id), unsent, pull.head().into(), false, cx));
        assert_eq!(page.times_shown(REPLY), 1);
        drop(slow);
        page.cx.run_until_parked();
        assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
        page.read();
        assert_eq!(page.times_shown(REPLY), 1);
    }
}

#[gpui::test]
fn a_change_isnt_sent_by_itself_when_the_review_goes_out_first(cx: &mut TestAppContext) {
    // After sending the review, Tarkka reads the pull request again, which can fail.
    for reads in [true, false] {
        let mut page = with_waiting_reply(cx);
        page.edit();
        page.write(CHANGED);
        page.forge
            .fail_reads((!reads).then_some(ForgeProblem::Offline));
        page.send_review();
        assert_eq!(page.times_shown(REPLY), 1);
        let why = EarlierTextArrived.to_string();
        assert_eq!(page.draft(), Some((CHANGED.into(), Some(why))));
        assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
        assert!(page.on_github(CHANGED).is_empty());
        page.send();
        assert_eq!(page.on_github(CHANGED), [Saved::InTheThread]);
    }
}

#[gpui::test]
fn an_unchanged_reply_leaves_its_box_when_the_review_goes_out(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.edit();
    assert!(page.draft().is_some());
    let unsaved = page.update(|pull, _, _| pull.unsaved(Vec::new()).comments);
    assert!(unsaved.is_empty());
    page.send_review();
    assert_eq!(page.draft(), None);
    assert_eq!(page.times_shown(REPLY), 1);
}

#[gpui::test]
fn a_change_to_a_reply_that_was_deleted_on_github_becomes_a_new_reply(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.edit();
    page.write(CHANGED);
    let on_forge = page.update(|pull, _, _| pull.waiting_replies().next().unwrap().id_in_thread());
    page.forge.delete_comment(&on_forge).unwrap();
    page.read();
    assert_eq!(page.draft(), Some((CHANGED.into(), None)));
    page.send();
    assert_eq!(page.on_github(CHANGED), [Saved::InTheThread]);
}

#[gpui::test]
fn a_change_saved_while_the_review_goes_out_becomes_a_reply_in_the_next_review(
    cx: &mut TestAppContext,
) {
    for reads in [true, false] {
        let mut page = with_waiting_reply(cx);
        page.edit();
        page.write(CHANGED);
        let slow = page.update(|pull, _, cx| pull.hold(cx));
        page.send_review();
        page.send();
        page.forge
            .fail_reads((!reads).then_some(ForgeProblem::Offline));
        drop(slow);
        page.cx.run_until_parked();
        assert_eq!(page.times_shown(REPLY), 1);
        assert_eq!(page.times_shown(CHANGED), 1);
        assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
        assert_eq!(page.on_github(CHANGED), [Saved::InTheUnsentReview]);
    }
}

#[gpui::test]
fn a_reply_deleted_while_the_review_goes_out_is_back_in_its_thread(cx: &mut TestAppContext) {
    for reads in [true, false] {
        let mut page = with_waiting_reply(cx);
        // Without another comment there would be no review left to send.
        page.start_review();
        let on_forge =
            page.update(|pull, _, _| pull.waiting_replies().next().unwrap().id_in_thread());
        let slow = page.update(|pull, _, cx| pull.hold(cx));
        page.send_review();
        let (id, _) = page.delete();
        assert!(!page.update(|pull, _, _| pull.is_reply_back(id, &on_forge)));
        page.forge
            .fail_reads((!reads).then_some(ForgeProblem::Offline));
        drop(slow);
        page.cx.run_until_parked();
        assert!(page.update(|pull, _, _| pull.is_reply_back(id, &on_forge)));
        assert_eq!(page.times_shown(REPLY), 1);
        assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
    }
}

#[gpui::test]
fn text_that_couldnt_be_saved_outlives_its_thread(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.edit();
    page.write(CHANGED);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.lose_writes();
    page.send();
    page.reconnect();
    let comments = page.update(|pull, thread, _| {
        let comments = &pull.known_thread(thread).unwrap().comments;
        let ids = comments
            .iter()
            .map(|it| it.on_forge.as_ref().unwrap().id.clone());
        ids.collect::<Vec<_>>()
    });
    for id in comments {
        page.forge.delete_comment(&id).unwrap();
    }
    page.read();
    assert_eq!(page.update(|pull, _, _| pull.failed_comments()), 0);
    let unsaved = page.update(|pull, _, _| pull.unsaved(Vec::new()).comments);
    assert_eq!(unsaved.len(), 1);
    assert_eq!(unsaved[0].thread.comments[0].text, CHANGED);
}

#[gpui::test]
fn the_same_words_in_another_thread_arent_mistaken_for_the_reply(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    let (id, unsent) = page.delete();
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.lose_writes();
    page.update(|pull, _, cx| pull.put(Some(id), unsent, pull.head().into(), false, cx));
    page.reconnect();
    let (pull, other) = page.update(|pull, thread, _| {
        let full = pull.known().full().unwrap();
        let mut threads = full.threads.iter().filter_map(|it| it.on_forge.as_ref());
        let other = threads.find(|it| it.id != *thread).unwrap();
        (full.pull.id.clone(), other.id.clone())
    });
    page.forge.reply(&pull, &other, REPLY, true).unwrap();
    page.try_again();
    assert_eq!(page.times_shown(REPLY), 1);
    assert_eq!(page.on_github(REPLY).len(), 2);
}

#[gpui::test]
fn quitting_asks_once_about_a_change_that_couldnt_be_saved(cx: &mut TestAppContext) {
    let mut page = with_waiting_reply(cx);
    page.edit();
    page.write(CHANGED);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.send();
    page.edit();
    let latest = format!("{CHANGED} Bye.");
    for text in [CHANGED, &latest] {
        page.write(text);
        let unsaved = page.update(|pull, _, _| pull.unsaved(Vec::new()).comments);
        let texts = unsaved.iter().map(|it| &*it.thread.comments[0].text);
        assert_eq!(texts.collect::<Vec<_>>(), [text]);
    }
}

#[gpui::test]
fn a_reply_that_went_out_from_githubs_site_isnt_saved_again(cx: &mut TestAppContext) {
    // GitHub's answer got lost for a new reply, or for a change to one.
    for changed in [false, true] {
        let mut page = with_waiting_reply(cx);
        let text = if changed { CHANGED } else { "And thanks." };
        if changed {
            page.edit();
        }
        page.write(text);
        page.lose_answers();
        page.send();
        page.reconnect();
        let pull = page.update(|pull, _, _| pull.known().pull().clone());
        let review = NewReview::default();
        (page.forge.send_review(&pull.id, &pull.head_commit, &review)).unwrap();
        page.try_again();
        assert_eq!(page.times_shown(text), 1);
        assert_eq!(page.on_github(text), [Saved::InTheThread]);
        assert_eq!(page.update(|pull, _, _| pull.waiting()), 0);
    }
}
