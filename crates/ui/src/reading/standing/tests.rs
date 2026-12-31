use gpui::{TestAppContext, size};
use model::{
    Block, ForgeBackend as _, ForgeProblem, MergeQueue, Mergeable, MergedBy, PullRequest,
    PullRequestState, QueuePlace, StateChange,
    fixtures::{FailingRead, as_of, pull_requests},
};

use crate::{
    reading::{saving::tests::Shown, tests::settle},
    test_support::{px, secondary},
};

impl Shown<'_> {
    pub fn has(&mut self, what: &'static str) -> bool {
        self.cx.debug_bounds(what).is_some()
    }

    fn pick_action(&mut self, action: &'static str) {
        self.click("more-actions");
        self.click(action);
    }

    /// Has the page read what someone else did.
    fn change_elsewhere(&mut self, change: StateChange) {
        self.forge.change_state(&self.pull.id, change).unwrap();
        let reading = self.on_forge.update(self.cx, |pull, cx| pull.read(cx));
        reading.detach();
        settle(self.cx);
    }
}

#[gpui::test]
fn a_draft_is_marked_as_ready_and_made_one_again(cx: &mut TestAppContext) {
    let mut page = Shown::with(|full| full.change(StateChange::ConvertToDraft), cx);
    assert!(page.has("stands:Draft"));
    page.click("button:Mark as ready");
    assert!(page.has("stands:Ready to merge"));
    page.pick_action("menu-item:Convert to draft");
    assert!(page.has("stands:Draft"));
    assert!(page.read_there().pull.draft);
}

#[gpui::test]
fn closing_asks_first(cx: &mut TestAppContext) {
    let mut page = Shown::with(pull_requests::stack, cx);
    page.pick_action("menu-item:Close");
    assert!(page.has("confirm-warning") && !page.has("menu"));
    // Keys that act on the page don't reach it.
    page.press("r");
    assert!(!page.has("review-form"));
    page.press("escape");
    assert!(page.has("stands:Ready to merge") && !page.has("confirm-warning"));

    page.pick_action("menu-item:Close");
    page.press(&secondary("enter"));
    assert!(page.has("stands:Closed"));
    page.click("button:Reopen");
    assert!(page.has("stands:Ready to merge"));
}

#[gpui::test]
fn what_s_in_the_way_never_goes_behind_the_button(cx: &mut TestAppContext) {
    let blocked =
        |full: &mut PullRequest| full.mergeable = Some(Mergeable::Blocked(Block::Checks(3)));
    let page = Shown::with(blocked, cx);
    page.cx.simulate_resize(size(px(360.), px(480.)));
    settle(page.cx);
    let note = page.cx.debug_bounds("stands-note").unwrap();
    let button = page.cx.debug_bounds("button:Merge").unwrap();
    assert!(note.right() <= button.left());
}

#[gpui::test]
fn a_merged_one_shows_who_merged_it_beside_the_word(cx: &mut TestAppContext) {
    let merged = |full: &mut PullRequest| {
        full.pull.state = PullRequestState::Merged;
        full.mergeable = None;
        full.merged = Some(MergedBy {
            name: "ragna".into(),
            at: as_of(),
        });
    };
    let mut page = Shown::with(merged, cx);
    assert!(page.has("stands:Merged") && page.has("merged-by:ragna"));
    assert!(!page.has("stands-note"));
}

#[gpui::test]
fn one_closed_elsewhere_is_no_longer_asked_about(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.pick_action("menu-item:Close");
    page.change_elsewhere(StateChange::Close);
    assert!(page.has("stands:Closed") && !page.has("confirm-warning"));
    page.change_elsewhere(StateChange::Reopen);
    assert!(page.has("stands:Ready to merge") && !page.has("confirm-warning"));
    page.press("r");
    assert!(page.has("review-form"));
}

#[gpui::test]
fn a_change_shows_while_the_files_can_t_be_read(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.close();
    page.git.fail(Some(FailingRead::NoGit));
    page.open();
    page.pick_action("menu-item:Convert to draft");
    assert!(page.has("stands:Draft"));
    page.change_elsewhere(StateChange::Close);
    assert!(page.has("stands:Closed"));
}

#[gpui::test]
fn only_what_you_re_allowed_to_do_is_offered(cx: &mut TestAppContext) {
    let nothing = |full: &mut PullRequest| {
        full.can.clear();
        full.mergeable = None;
    };
    let mut page = Shown::with(nothing, cx);
    assert!(page.has("stands:Open"));
    assert!(!page.has("more-actions") && !page.has("button:Convert to draft"));
}

#[gpui::test]
fn a_change_that_didn_t_go_through_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let height = |page: &mut Shown| {
        page.view()
            .read_with(page.cx, |view, _| view.overview_height())
    };
    page.cx.simulate_resize(size(px(900.), px(900.)));
    settle(page.cx);
    let before = height(&mut page);
    page.forge.fail(Some(ForgeProblem::Offline));
    page.pick_action("menu-item:Convert to draft");
    assert!(page.has("not-changed") && page.has("stands:Ready to merge"));
    assert!(height(&mut page) > before, "it covers what's under it");
    page.forge.fail(None);
    page.pick_action("menu-item:Convert to draft");
    assert!(!page.has("not-changed") && page.has("stands:Draft"));
}

#[gpui::test]
fn leaving_the_queue_asks_first_when_it_takes_others_out_too(cx: &mut TestAppContext) {
    let queued = |full: &mut PullRequest| {
        pull_requests::stack(full);
        full.queue = Some(MergeQueue::default());
    };
    let mut page = Shown::with(queued, cx);
    page.press("m");
    page.press(&secondary("enter"));
    page.click("button:Leave the queue");
    assert!(page.has("confirm-warning"));
    page.press("escape");
    assert!(page.has("stands:In the merge queue") && !page.has("confirm-warning"));

    page.click("button:Leave the queue");
    page.change_elsewhere(StateChange::LeaveQueue);
    assert!(page.has("stands:Ready to merge") && !page.has("confirm-warning"));

    page.press("m");
    page.press(&secondary("enter"));
    page.click("button:Leave the queue");
    page.press(&secondary("enter"));
    assert!(page.has("stands:Ready to merge"));
}

#[gpui::test]
fn leaving_the_queue_asks_about_those_under_it_and_drafts_but_not_about_closed_ones(
    cx: &mut TestAppContext,
) {
    let with_none_above = |full: &mut PullRequest| {
        pull_requests::stack(full);
        let number = full.pull.number;
        let its_own = full.stack.iter().position(|pull| pull.number == number);
        full.stack.truncate(its_own.unwrap() + 1);
        full.queue = Some(MergeQueue::default());
    };
    fn with_only_drafts(full: &mut PullRequest) {
        pull_requests::stack(full);
        let number = full.pull.number;
        full.stack
            .retain(|pull| pull.draft || pull.number == number);
        full.queue = Some(MergeQueue::default());
    }
    let with_only_closed = |full: &mut PullRequest| {
        with_only_drafts(full);
        full.stack[1].state = PullRequestState::Closed;
    };
    let shown: [(fn(&mut PullRequest), _); 3] = [
        (with_none_above, true),
        (with_only_drafts, true),
        (with_only_closed, false),
    ];
    for (queued, asks) in shown {
        let mut page = Shown::with(queued, cx);
        page.press("m");
        page.press(&secondary("enter"));
        page.click("button:Leave the queue");
        assert_eq!(page.has("confirm-warning"), asks);
        assert_eq!(page.has("stands:Ready to merge"), !asks);
    }
}

#[gpui::test]
fn one_in_the_queue_has_no_button_for_someone_who_may_not_take_it_out(cx: &mut TestAppContext) {
    let queued = |full: &mut PullRequest| {
        full.queue = Some(MergeQueue {
            place: Some(QueuePlace::default()),
            ..MergeQueue::default()
        });
        full.can = vec![StateChange::Close];
        full.mergeable = None;
    };
    let mut page = Shown::with(queued, cx);
    assert!(page.has("stands:In the merge queue"));
    assert!(!page.has("button:Close") && !page.has("more-actions"));
}

#[gpui::test]
fn one_in_the_queue_isn_t_made_a_draft_there(cx: &mut TestAppContext) {
    let queued = |full: &mut PullRequest| full.queue = Some(MergeQueue::default());
    let mut page = Shown::with(queued, cx);
    page.press("m");
    page.press(&secondary("enter"));
    page.click("more-actions");
    assert!(page.has("menu-item:Close") && !page.has("menu-item:Convert to draft"));
    page.press("escape");

    page.change_elsewhere(StateChange::ConvertToDraft);
    assert!(page.has("stands:In the merge queue"));
    page.pick_action("menu-item:Mark as ready");
    assert!(page.has("stands:In the merge queue"));
    page.click("button:Leave the queue");
    assert!(page.has("stands:Ready to merge"));
}
