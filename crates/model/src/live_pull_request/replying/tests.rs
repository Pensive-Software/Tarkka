use std::sync::Arc;

use gpui::{Entity, TestAppContext};

use super::*;
use crate::{
    ForgeBackend as _, ForgeProblem, ReviewPlace,
    fixtures::{FakeForge, FakeGit, reading::everyday_on_forge},
};

const REPLY: &str = "Then it's covered.";

/// The first thread of a pull request, which the person can reply to.
struct Replying<'a> {
    forge: Arc<FakeForge>,
    pull: Entity<LivePullRequest>,
    thread: ForgeId,
    cx: &'a mut TestAppContext,
}

impl<'a> Replying<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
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

    fn update<T>(
        &mut self,
        act: impl FnOnce(&mut LivePullRequest, &ForgeId, &mut Context<LivePullRequest>) -> T,
    ) -> T {
        let thread = &self.thread;
        let done = (self.pull).update(self.cx, |pull, cx| act(pull, thread, cx));
        self.cx.run_until_parked();
        done
    }

    fn write(&mut self, text: &str) {
        self.update(|pull, thread, cx| pull.write_reply(thread, text.into(), cx));
    }

    fn send(&mut self) {
        self.update(|pull, thread, cx| pull.send_reply(thread, cx));
    }

    /// Has a comment wait for the review.
    fn comment(&mut self) -> crate::PendingId {
        let said = ReviewComment::local("", "Which berth?");
        let on = self.update(|pull, _, _| pull.known().full().unwrap().threads[0].path.clone());
        let unsent = UnsentComment {
            thread: ReviewThread::local(on, ReviewPlace::File, vec![said]),
            code: None,
            included: true,
            changes: None,
        };
        self.update(|pull, _, cx| pull.put(None, unsent, pull.head().to_string(), false, cx))
    }

    /// What's still written, and why it wasn't sent.
    fn draft(&mut self) -> Option<(String, Option<String>)> {
        self.update(|pull, thread, _| {
            let reply = pull.reply_to(thread)?;
            let why = reply.failed.as_ref().map(ToString::to_string);
            Some((reply.text.clone(), why))
        })
    }

    /// How often the thread here says `text`.
    fn here(&mut self, text: &str) -> usize {
        self.update(|pull, thread, _| {
            let said = pull.known_thread(thread).unwrap().comments.iter();
            said.filter(|comment| comment.text == text).count()
        })
    }

    /// Whether each reply on the forge that says `text` waits for a review.
    fn there(&mut self, text: &str) -> Vec<bool> {
        self.answers();
        let known = self.update(|pull, _, _| (pull.repository().clone(), pull.known.pull().number));
        let full = self.forge.pull_request(&known.0, known.1).unwrap();
        let comments = full.threads.into_iter().flat_map(|thread| thread.comments);
        let said = comments.filter(|comment| comment.text == text);
        said.map(|comment| comment.on_forge.unwrap().pending)
            .collect()
    }

    /// The forge takes what's written from now on, and doesn't say so.
    fn goes_quiet(&self) {
        self.forge.fail_writes(Some(WriteProblem::Unanswered));
        self.forge.fail_reads(Some(ForgeProblem::Offline));
    }

    fn answers(&self) {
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
    assert_eq!(page.here(REPLY), 1);
    assert!(page.there(REPLY).is_empty());
    drop(slow);
    page.cx.run_until_parked();
    assert_eq!(page.draft(), None);
    assert_eq!(page.here(REPLY), 1);
    assert_eq!(page.there(REPLY), [false]);
}

#[gpui::test]
fn one_that_couldnt_be_sent_can_be_sent_again(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.write(REPLY);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.send();
    let (text, why) = page.draft().unwrap();
    assert!(text == REPLY && why.is_some());
    assert_eq!(page.here(REPLY), 0);
    let left = page.update(|pull, _, _| pull.unsaved(Vec::new()).comments);
    assert_eq!(left[0].thread.comments[0].text, REPLY);
    page.answers();
    page.send();
    assert_eq!(page.draft(), None);
    assert_eq!(page.there(REPLY), [false]);
}

#[gpui::test]
fn with_a_review_started_it_goes_out_with_that(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.comment();
    page.write(REPLY);
    page.send();
    assert_eq!(page.there(REPLY), [true]);
    assert_eq!(page.update(|pull, _, _| pull.waiting()), 2);
    // Nothing can be read back after.
    page.forge.fail_reads(Some(ForgeProblem::Offline));
    page.update(|pull, _, cx| pull.send_review(pull.head().to_string(), cx));
    assert_eq!(page.there(REPLY), [false]);
    assert_eq!(page.update(|pull, _, _| pull.waiting()), 0);
}

#[gpui::test]
fn one_for_the_review_stays_for_it_when_its_tried_again(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    let comment = page.comment();
    page.write(REPLY);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.send();
    page.answers();
    page.update(|pull, _, cx| pull.delete(comment, cx));
    assert_eq!(page.update(|pull, _, _| pull.failed_comments()), 1);
    page.update(|pull, _, cx| pull.try_failed_again(cx));
    assert_eq!(page.there(REPLY), [true]);
}

#[gpui::test]
fn one_the_forge_took_without_an_answer_isnt_sent_twice(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.write(REPLY);
    page.goes_quiet();
    page.send();
    assert!(page.update(|pull, thread, _| pull.reply_to(thread).unwrap().is_unsure()));
    // Giving it up and taking that back doesn't make it forget.
    page.update(|pull, thread, cx| {
        let reply = pull.take_reply(thread, cx).unwrap();
        pull.put_reply_back(reply, cx);
    });
    page.answers();
    page.send();
    assert_eq!(page.draft(), None);
    assert_eq!(page.there(REPLY), [false]);

    // One that never arrived is sent, though it says the same.
    page.write(REPLY);
    page.forge.lose_writes();
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.send();
    assert_eq!(page.there(REPLY), [false]);
    page.send();
    assert_eq!(page.there(REPLY), [false, false]);
}

#[gpui::test]
fn words_changed_after_no_answer_wait_when_the_first_ones_arrived(cx: &mut TestAppContext) {
    let mut page = Replying::new(cx);
    page.write(REPLY);
    page.goes_quiet();
    page.send();
    let changed = format!("{REPLY} Thanks.");
    page.write(&changed);
    page.answers();
    page.send();
    assert_eq!(page.here(REPLY), 1);
    let why = ArrivedBefore.to_string();
    assert_eq!(page.draft(), Some((changed.clone(), Some(why))));
    assert!(page.there(&changed).is_empty());
    page.send();
    assert_eq!(page.there(&changed), [false]);
}
