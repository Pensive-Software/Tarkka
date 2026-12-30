use components::SENT_FOR;
use gpui::{TestAppContext, size};
use model::{
    ForgeId, ForgeProblem, NewReview, PullRequest, Remark, ReviewComment, Verdict, WriteProblem,
    fixtures::reading,
};

use crate::{
    reading::{
        ReadingView,
        saving::tests::{Shown, saved},
        tests::settle,
    },
    test_support::{px, secondary},
};

impl Shown<'_> {
    /// Opens the form and writes `text` in place of what's there.
    fn write_review(&mut self, text: &str) {
        self.press("r");
        self.press(&secondary("a"));
        self.cx.simulate_input(text);
        settle(self.cx);
    }

    fn written(&mut self) -> NewReview {
        (self.on_forge).read_with(self.cx, |forge, _| forge.review().written.clone())
    }

    /// What the form says went wrong.
    fn why_not(&mut self) -> Option<String> {
        self.on_forge.read_with(self.cx, |forge, _| {
            let review = forge.review();
            let error = review.failed.as_ref()?;
            Some(super::not_sent(error, review, forge.repository()))
        })
    }

    fn form_is_open(&mut self) -> bool {
        self.cx.debug_bounds("review-form").is_some()
    }

    /// Whether the summary that quitting would ask about may be sent, or `None` without one.
    fn may_be_sent(&mut self) -> Option<bool> {
        let pages = self.pages_asked_about();
        let mut summaries = pages.iter().filter_map(|page| page.summary.as_ref());
        summaries.next().map(|summary| summary.may_be_sent)
    }

    /// The verdict and the words of each review that `me` sent.
    fn sent(&self) -> Vec<(Verdict, String)> {
        self.forge.fail_reads(None);
        let full = self.read_there();
        let mine = |remark: &&Remark| remark.author == full.me;
        let mine = full.remarks.iter().filter(mine);
        mine.filter_map(|it| Some((it.verdict?, it.text.clone())))
            .collect()
    }
}

#[gpui::test]
fn a_review_goes_out_with_its_comments(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.write_review("Nearly there.");
    page.click("segment:Ask for changes");
    page.press(&secondary("enter"));
    let sent = [(Verdict::ChangesRequested, "Nearly there.".into())];
    assert_eq!(page.sent(), sent);
    assert!(page.there().is_empty() && page.here().is_empty());
    assert!(!page.form_is_open());
    assert_eq!(page.written(), NewReview::default());
    let shown = page.view().read_with(page.cx, |view, _| {
        let overview = view.overview().unwrap();
        let full = overview.known.full().unwrap();
        let last = full.remarks.last().unwrap().text.clone();
        let threads = view.comments.unresolved();
        (
            last,
            threads.filter(|it| it.text() == "Which berth?").count(),
        )
    });
    assert_eq!(shown, ("Nearly there.".into(), 1));
    assert!(page.cx.debug_bounds("button:Review sent").is_some());
    page.cx.executor().advance_clock(SENT_FOR);
    settle(page.cx);
    assert!(page.cx.debug_bounds("button:Submit review").is_some());
}

#[gpui::test]
fn the_button_that_s_only_an_icon_in_a_narrow_window_opens_the_form(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let wide = page.cx.debug_bounds("button:Submit review").unwrap();
    page.cx.simulate_resize(size(px(500.), px(800.)));
    settle(page.cx);
    let icon = page.cx.debug_bounds("button:Submit review").unwrap();
    assert!(icon.size.width < wide.size.width / 2.);
    page.click("button:Submit review");
    assert!(page.form_is_open());
}

#[gpui::test]
fn one_that_changes_no_files_can_be_reviewed_too(cx: &mut TestAppContext) {
    let mut page = Shown::with(|full| full.threads.clear(), cx);
    page.close();
    let undo_it_all = |base: &_, head: &mut _| *head = Clone::clone(base);
    let pushed = reading::push(
        &page.git,
        &page.forge,
        &page.repository,
        &page.pull,
        undo_it_all,
    );
    page.pull = pushed;
    page.open();
    let files = |page: &Shown| page.view().read_with(page.cx, |view, _| view.files.len());
    assert_eq!(files(&page), 0);
    page.click("button:Submit review");
    assert!(page.form_is_open());
}

#[gpui::test]
fn a_reply_left_waiting_on_the_forge_goes_with_it(cx: &mut TestAppContext) {
    const REPLY: &str = "Then it's covered.";
    let waits = |full: &mut PullRequest| {
        let said = &mut full.threads[0].comments;
        let mut reply = ReviewComment::local(full.me.to_string(), REPLY);
        let mut on_forge = said[0].on_forge.clone().unwrap();
        (on_forge.id, on_forge.pending) = (ForgeId("reply".into()), true);
        reply.on_forge = Some(on_forge);
        said.push(reply);
    };
    let mut page = Shown::with(waits, cx);
    page.click("button:Submit review 1");
    page.press(&secondary("enter"));
    assert!(!page.form_is_open());
    let threads = page.read_there().threads.into_iter();
    let mut said = threads.flat_map(|thread| thread.comments);
    let reply = said.find(|comment| comment.text == REPLY).unwrap();
    assert!(!reply.on_forge.unwrap().pending);
}

#[gpui::test]
fn only_an_approval_can_say_nothing(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.write_review(" ");
    page.press(&secondary("enter"));
    page.click("segment:Ask for changes");
    page.press(&secondary("enter"));
    assert!(page.sent().is_empty() && page.form_is_open());
    page.click("segment:Approve");
    page.press(&secondary("enter"));
    assert_eq!(page.sent(), [(Verdict::Approved, String::new())]);
}

#[gpui::test]
fn someones_own_pull_request_only_takes_comments(cx: &mut TestAppContext) {
    let mut page = Shown::with(|full| full.pull.author = full.me.clone(), cx);
    page.write_review("Ready for a look.");
    page.click("segment:Approve");
    assert_eq!(page.written().verdict, Verdict::Commented);
    page.press(&secondary("enter"));
    let sent = [(Verdict::Commented, "Ready for a look.".into())];
    assert_eq!(page.sent(), sent);
}

#[gpui::test]
fn one_that_couldnt_be_sent_stays_in_the_form(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.write_review("Nearly there.");
    page.forge.fail(Some(ForgeProblem::Offline));
    page.press(&secondary("enter"));
    let why = "Can't reach GitHub. Nothing was sent.";
    assert_eq!(page.why_not().as_deref(), Some(why));
    assert!(page.form_is_open());
    assert_eq!(page.written().text, "Nearly there.");
    assert_eq!(page.here(), [saved("Which berth?")]);
    page.press("escape");
    assert!(page.cx.debug_bounds("button:Review not sent").is_some());
    page.forge.fail(None);
    page.click("button:Review not sent");
    page.click("button:Try again");
    assert_eq!(page.sent().len(), 1);
    assert!(page.here().is_empty());
}

#[gpui::test]
fn one_sent_without_an_answer_isnt_sent_twice(cx: &mut TestAppContext) {
    const UNSURE: &str = "GitHub didn't answer, so this may be sent already. Trying again checks \
                          that first.";
    let mut page = Shown::new(cx);
    // Reading it back shows that it went.
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.write_review("Nearly there.");
    page.press(&secondary("enter"));
    assert_eq!(page.sent().len(), 1);
    assert!(!page.form_is_open());

    // Reading it back gets no answer either, until later.
    page.write_review("One more thing.");
    page.forge.fail_reads(Some(ForgeProblem::Offline));
    page.press(&secondary("enter"));
    assert_eq!(page.why_not().as_deref(), Some(UNSURE));
    assert_eq!(page.written().text, "One more thing.");
    page.forge.fail_writes(None);
    page.press(&secondary("enter"));
    assert_eq!(page.written().text, "One more thing.");
    page.forge.fail_reads(None);
    page.press(&secondary("enter"));
    assert_eq!(page.sent().len(), 2);
    assert_eq!(page.written().text, "");

    // Only its comment shows that it went.
    page.comment("Which berth?");
    page.press("r");
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.fail_reads(Some(ForgeProblem::Offline));
    page.press(&secondary("enter"));
    assert_eq!(page.why_not().as_deref(), Some(UNSURE));
    page.forge.fail_writes(None);
    page.forge.fail_reads(None);
    page.press(&secondary("enter"));
    assert_eq!(page.why_not(), None);
    assert!(page.here().is_empty() && !page.form_is_open());
}

#[gpui::test]
fn one_that_never_arrived_is_sent_when_its_tried_again(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.write_review("Nearly there.");
    page.press(&secondary("enter"));
    // The one before says the same, and isn't it.
    page.comment("Which berth?");
    page.write_review("Nearly there.");
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.lose_writes();
    page.press(&secondary("enter"));
    assert!(page.sent().len() == 1 && page.form_is_open());
    page.forge.fail_writes(None);
    page.press(&secondary("enter"));
    assert_eq!(page.sent().len(), 2);
    assert!(page.there().is_empty() && page.here().is_empty());
}

#[gpui::test]
fn its_comments_go_even_when_it_cant_be_read_back(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.press("r");
    page.forge.fail_reads(Some(ForgeProblem::Offline));
    page.press(&secondary("enter"));
    assert!(page.here().is_empty() && !page.form_is_open());
    assert_eq!(page.why_not(), None);
}

#[gpui::test]
fn it_waits_for_a_comment_that_isnt_saved(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    // The forge has it, and gave no answer.
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.fail_reads(Some(ForgeProblem::Offline));
    page.comment("Which berth?");
    page.write_review("Nearly there.");
    page.forge.fail_writes(None);
    page.press(&secondary("enter"));
    assert!(page.sent().is_empty());
    page.click("button:Try again");
    assert_eq!(page.there().len(), 1);
    page.press(&secondary("enter"));
    assert_eq!(page.sent().len(), 1);
    let threads = page.read_there().threads.into_iter();
    let texts = threads.map(|thread| thread.comments[0].text.clone());
    assert_eq!(texts.filter(|text| text == "Which berth?").count(), 1);
}

#[gpui::test]
fn it_waits_for_a_comment_thats_being_changed(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.click("button:Edit");
    page.press(&secondary("a"));
    page.cx.simulate_input("Which pier?");
    page.click("button:Submit review 1");
    page.cx.simulate_input("Nearly there.");
    page.press(&secondary("enter"));
    assert!(page.sent().is_empty() && page.form_is_open());
    page.click("button:Go to it");
    page.press(&secondary("enter"));
    assert_eq!(page.texts_there(), ["Which pier?"]);
    page.press("r");
    page.press(&secondary("enter"));
    assert_eq!(page.sent().len(), 1);
    assert!(page.here().is_empty() && page.there().is_empty());
}

#[gpui::test]
fn a_comment_added_while_it_goes_out_waits_for_the_next(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.comment("Which berth?");
    page.write_review("Nearly there.");
    let slow = page.hold();
    page.press(&secondary("enter"));
    page.press("escape");
    page.comment("And when?");
    drop(slow);
    settle(page.cx);
    assert_eq!(page.sent().len(), 1);
    assert_eq!(page.here(), [saved("And when?")]);
    assert_eq!(page.texts_there(), ["And when?"]);
}

#[gpui::test]
fn whats_written_stays_until_its_sent(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let mut other = page.beside();
    other.press("r");
    page.write_review("Nearly");
    page.press("escape");
    assert!(!page.form_is_open());
    page.close();
    page.open();
    other.cx.simulate_input(" there.");
    settle(other.cx);
    page.press("r");
    page.press(&secondary("enter"));
    assert_eq!(page.sent(), [(Verdict::Commented, "Nearly there.".into())]);
    settle(other.cx);
    assert!(!other.form_is_open());

    // What's typed while it goes out is for the next one.
    page.write_review("One more thing.");
    let slow = page.hold();
    page.press(&secondary("enter"));
    page.write_review("And another.");
    drop(slow);
    settle(page.cx);
    assert_eq!(page.sent().len(), 2);
    assert_eq!(page.written().text, "And another.");
    assert!(page.form_is_open());
}

#[gpui::test]
fn quitting_asks_about_a_summary_once(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let _other = page.beside();
    page.write_review(" ");
    assert!(page.pages_asked_about().is_empty());
    page.write_review("Nearly there.");
    page.forge.fail(Some(ForgeProblem::Offline));
    page.press("escape");
    page.comment("Which berth?");
    for _ in 0..2 {
        let pages = page.pages_asked_about();
        let summaries = pages.iter().map(|page| page.summary.as_ref().unwrap());
        let summaries: Vec<_> = summaries.map(|summary| &*summary.text).collect();
        assert_eq!(summaries, ["Nearly there."]);
        assert_eq!(pages[0].comments.len(), 1);
        page.close();
    }
}

/// Not even one that isn't saved, which only Tarkka has.
#[gpui::test]
fn copying_on_a_pull_request_discards_nothing(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.write_review("Nearly there.");
    page.press("escape");
    page.forge.fail(Some(ForgeProblem::Offline));
    page.comment("Which berth?");
    page.view().update_in(page.cx, ReadingView::toggle_comments);
    settle(page.cx);
    page.click("button:Copy 1 as prompt");
    let copied = page.cx.read_from_clipboard().and_then(|it| it.text());
    assert!(copied.unwrap().contains("Which berth?"));
    let pages = page.pages_asked_about();
    assert_eq!(pages[0].comments.len(), 1);
    assert_eq!(pages[0].summary.as_ref().unwrap().text, "Nearly there.");
}

#[gpui::test]
fn quitting_says_when_a_summary_may_be_sent(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.write_review("Nearly there.");
    page.forge.fail(Some(ForgeProblem::Offline));
    page.press(&secondary("enter"));
    assert_eq!(page.may_be_sent(), Some(false));

    page.forge.fail(None);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.fail_reads(Some(ForgeProblem::Offline));
    let slow = page.hold();
    page.press(&secondary("enter"));
    assert_eq!(page.may_be_sent(), Some(true), "it's on its way");
    drop(slow);
    settle(page.cx);
    assert_eq!(page.may_be_sent(), Some(true), "nobody answered");

    page.forge.fail_writes(None);
    page.forge.fail_reads(None);
    page.press(&secondary("enter"));
    assert_eq!(page.may_be_sent(), None);
}
