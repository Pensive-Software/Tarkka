use std::sync::Arc;

use gpui::{Entity, TestAppContext};

use super::*;
use crate::{
    ForgeBackend as _, ForgeProblem, ReviewPlace,
    fixtures::{FakeForge, FakeGit, reading::everyday_on_forge},
};

pub const REPLY: &str = "Then it's covered.";

/// Where a reply is on GitHub.
#[derive(Debug, PartialEq)]
pub enum Saved {
    InTheThread,
    InTheUnsentReview,
}

/// A pull request, with the first of its threads to reply to.
pub struct Replying<'a> {
    pub forge: Arc<FakeForge>,
    pub pull: Entity<LivePullRequest>,
    pub thread: ForgeId,
    pub cx: &'a mut TestAppContext,
}

impl<'a> Replying<'a> {
    pub fn new(cx: &'a mut TestAppContext) -> Self {
        let git = FakeGit::default();
        let (_, forge, pull) = cx.update(|cx| everyday_on_forge(&git, |_| {}, cx));
        pull.update(cx, |pull, cx| pull.read(cx)).detach();
        cx.run_until_parked();
        let thread = pull.read_with(cx, |pull, _| {
            let threads = &pull.known().full().unwrap().threads;
            threads[0].on_forge.clone().unwrap().id
        });
        Self {
            forge,
            pull,
            thread,
            cx,
        }
    }

    pub fn update<T>(
        &mut self,
        act: impl FnOnce(&mut LivePullRequest, &ForgeId, &mut Context<LivePullRequest>) -> T,
    ) -> T {
        let thread = &self.thread;
        let done = (self.pull).update(self.cx, |pull, cx| act(pull, thread, cx));
        self.cx.run_until_parked();
        done
    }

    pub fn write(&mut self, text: &str) {
        self.update(|pull, thread, cx| pull.write_reply(thread, text.into(), cx));
    }

    pub fn send(&mut self) {
        self.update(|pull, thread, cx| pull.send_reply(thread, cx));
    }

    /// Starts a review, by adding a comment to it.
    pub fn start_review(&mut self) -> crate::PendingId {
        let said = ReviewComment::local("", "Which berth?");
        let on = self.update(|pull, _, _| pull.known().full().unwrap().threads[0].path.clone());
        let unsent = UnsentComment {
            thread: ReviewThread::local(on, ReviewPlace::File, vec![said]),
            code: None,
            included: true,
            answers: None,
            changes: None,
        };
        self.update(|pull, _, cx| pull.put(None, unsent, pull.head().to_string(), false, cx))
    }

    /// The text of the reply that's still being written, and why it couldn't be sent.
    pub fn draft(&mut self) -> Option<(String, Option<String>)> {
        self.update(|pull, thread, _| {
            let reply = pull.reply_to(thread)?;
            let why = reply.failed.as_ref().map(ToString::to_string);
            Some((reply.text.clone(), why))
        })
    }

    pub fn times_shown(&mut self, text: &str) -> usize {
        self.update(|pull, thread, _| {
            let said = pull.known_thread(thread).unwrap().comments.iter();
            said.filter(|comment| comment.text == text).count()
        })
    }

    /// Where GitHub has each reply that says `text`.
    pub fn on_github(&mut self, text: &str) -> Vec<Saved> {
        self.reconnect();
        let known = self.update(|pull, _, _| (pull.repository().clone(), pull.known.pull().number));
        let full = self.forge.pull_request(&known.0, known.1).unwrap();
        let comments = full.threads.into_iter().flat_map(|thread| thread.comments);
        let said = comments.filter(|comment| comment.text == text);
        said.map(|comment| match comment.on_forge.unwrap().pending {
            true => Saved::InTheUnsentReview,
            false => Saved::InTheThread,
        })
        .collect()
    }

    /// From now on GitHub gets what's sent to it, but none of its answers reach Tarkka.
    pub fn lose_answers(&self) {
        self.forge.fail_writes(Some(WriteProblem::Unanswered));
        self.forge.fail_reads(Some(ForgeProblem::Offline));
    }

    pub fn reconnect(&self) {
        self.forge.fail(None);
        self.forge.fail_reads(None);
        self.forge.fail_writes(None);
    }
}

#[gpui::test]
fn a_reply_shows_in_its_thread_while_its_sent(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.write(REPLY);
    let slow = page.update(|pull, _, cx| pull.hold(cx));
    page.send();
    page.send();
    assert_eq!(page.times_shown(REPLY), 1);
    assert!(page.on_github(REPLY).is_empty());
    drop(slow);
    page.cx.run_until_parked();
    assert_eq!(page.draft(), None);
    assert_eq!(page.times_shown(REPLY), 1);
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
}

#[gpui::test]
fn a_reply_that_couldnt_be_sent_can_be_sent_again(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.write(REPLY);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.send();
    let (text, why) = page.draft().unwrap();
    assert!(text == REPLY && why.is_some());
    assert_eq!(page.times_shown(REPLY), 0);
    let left = page.update(|pull, _, _| pull.unsaved(Vec::new()).comments);
    assert_eq!(left[0].thread.comments[0].text, REPLY);
    page.reconnect();
    page.send();
    assert_eq!(page.draft(), None);
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
}

#[gpui::test]
fn a_reply_written_during_a_review_is_sent_with_the_review(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.start_review();
    page.write(REPLY);
    page.send();
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
    assert_eq!(page.update(|pull, _, _| pull.waiting()), 2);
    // Reading the pull request fails after the review is sent, so nothing but the review itself says
    // that the reply was sent.
    page.forge.fail_reads(Some(ForgeProblem::Offline));
    page.update(|pull, _, cx| pull.send_review(pull.head().to_string(), cx));
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
    assert_eq!(page.update(|pull, _, _| pull.waiting()), 0);
}

#[gpui::test]
fn a_reply_that_couldnt_be_saved_in_the_review_still_goes_there_when_tried_again(
    cx: &mut TestAppContext,
) {
    let mut page = Replying::new(cx);
    let comment = page.start_review();
    page.write(REPLY);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.send();
    page.reconnect();
    page.update(|pull, _, cx| pull.delete(comment, cx));
    assert_eq!(page.update(|pull, _, _| pull.failed_comments()), 1);
    page.update(|pull, _, cx| pull.try_failed_again(cx));
    assert_eq!(page.on_github(REPLY), [Saved::InTheUnsentReview]);
}

#[gpui::test]
fn a_reply_that_arrived_without_an_answer_isnt_sent_twice(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.write(REPLY);
    page.lose_answers();
    page.send();
    assert!(page.update(|pull, thread, _| pull.reply_to(thread).unwrap().may_have_arrived()));
    // Discarding the reply and undoing that keeps the note that the reply may have arrived.
    page.update(|pull, thread, cx| {
        let reply = pull.take_reply(thread, cx).unwrap();
        pull.put_reply_back(reply, cx);
    });
    page.reconnect();
    page.send();
    assert_eq!(page.draft(), None);
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);

    // Now a second reply with the same text gets lost on its way to GitHub. The first reply isn't
    // mistaken for the second, so the second is sent again.
    page.write(REPLY);
    page.forge.lose_writes();
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.send();
    assert_eq!(page.on_github(REPLY), [Saved::InTheThread]);
    page.send();
    assert_eq!(
        page.on_github(REPLY),
        [Saved::InTheThread, Saved::InTheThread]
    );
}

#[gpui::test]
fn a_changed_reply_isnt_sent_when_its_earlier_text_arrived(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.write(REPLY);
    page.lose_answers();
    page.send();
    let changed = format!("{REPLY} Thanks.");
    page.write(&changed);
    page.reconnect();
    page.send();
    assert_eq!(page.times_shown(REPLY), 1);
    let why = EarlierTextArrived.to_string();
    assert_eq!(page.draft(), Some((changed.clone(), Some(why))));
    assert!(page.on_github(&changed).is_empty());
    page.send();
    assert_eq!(page.on_github(&changed), [Saved::InTheThread]);
}
