use components::DONE_FOR;
use gpui::{SharedString, TestAppContext, size};
use model::{
    Block, CommitOnForge, ForgeBackend as _, ForgeProblem, MergeMethod, MergeQueue, Mergeable,
    Notices, PullRequest, PullRequestLists, PullRequestState, PullRequests, Severity, StateChange,
    WriteProblem,
    fixtures::{FailingRead, pull_requests, reading},
};

use super::makes;
use crate::{
    reading::{ReadingEvent, saving::tests::Shown, tests::settle},
    test_support::{px, secondary},
};

impl Shown<'_> {
    /// Writes `text` in the field that has the keyboard, in place of what's there.
    fn overwrite(&mut self, text: &str) {
        self.press(&secondary("a"));
        self.cx.simulate_input(text);
        settle(self.cx);
    }

    /// The method, title and body of the last merge that was asked for.
    fn merged(&self) -> Option<(MergeMethod, String, String)> {
        let (_, merge) = self.forge.merges().pop()?;
        Some((merge.method, merge.title, merge.body))
    }

    /// Merges it, or adds it to the queue, and waits until the form is closed again.
    pub fn merge(&mut self) {
        self.press("m");
        self.press(&secondary("enter"));
        self.wait_until_said();
    }

    fn wait_until_said(&mut self) {
        self.cx.executor().advance_clock(DONE_FOR);
        settle(self.cx);
    }

    fn toasts(&mut self) -> Vec<(Severity, SharedString)> {
        let notices = self.cx.update(|_, cx| Notices::global(cx));
        notices.read_with(self.cx, |notices, _| {
            let toasts = notices.toasts().iter();
            let toasts = toasts.map(|(_, it)| (it.severity, it.title.clone()));
            toasts.collect()
        })
    }

    fn read_again(&mut self) {
        let reading = self.on_forge.update(self.cx, |pull, cx| pull.read(cx));
        reading.detach();
        settle(self.cx);
    }
}

#[gpui::test]
fn it_merges_with_the_message_in_the_form(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.click("button:Merge");
    page.overwrite("Hold them");
    page.press("tab");
    page.cx.simulate_input("For late trains.");
    page.press(&secondary("enter"));
    let sent = (
        MergeMethod::Squash,
        "Hold them".into(),
        "For late trains.".into(),
    );
    assert_eq!(page.merged(), Some(sent));
    assert!(page.has("stands:Merged") && page.has("button:Merged"));
    page.wait_until_said();
    assert!(!page.has("merge-form"));
    assert_eq!(page.toasts(), []);
    assert_eq!(page.read_there().pull.state, PullRequestState::Merged);
    // The keyboard is the page's again.
    page.press("?");
    assert!(page.has("key-list"));
}

#[gpui::test]
fn each_method_keeps_its_own_message(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    page.overwrite("Hold them");
    page.click("segment:Rebase");
    assert!(!page.has("message:Title"));
    page.click("segment:Merge commit");
    page.press("escape");
    assert!(!page.has("merge-form"));

    page.press("m");
    page.press(&secondary("enter"));
    let way = page.read_there().ways.remove(1);
    assert_eq!(page.merged(), Some((way.method, way.title, way.body)));
}

#[gpui::test]
fn the_copy_key_leaves_the_lines_behind_the_form_alone(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space");
    page.press("m");
    page.click("segment:Rebase");
    page.press(&secondary("c"));
    assert!(page.cx.read_from_clipboard().is_none());
    page.press("escape");
    page.press(&secondary("c"));
    assert!(page.cx.read_from_clipboard().is_some(), "a line is picked");
}

#[gpui::test]
fn it_starts_with_the_way_you_merged_last(cx: &mut TestAppContext) {
    let mut page = Shown::with(pull_requests::stack, cx);
    let full = page.read_there();
    let mut open = full.stack.iter();
    let lowest = open.find(|pull| pull.state == PullRequestState::Open);
    let (lowest, way) = (lowest.unwrap().clone(), full.ways[1].clone());
    let repository = page.repository.clone();
    let under = page.forge.pull_request(&repository, lowest.number).unwrap();
    let plan = under.merge_plan(lowest.head_commit.clone());
    page.cx.update(|_, cx| {
        let lists = PullRequestLists::global(cx);
        let open = lists.update(cx, |lists, cx| lists.open(repository, lowest, cx));
        open.unwrap()
            .update(cx, |pull, cx| pull.merge(plan, way, cx));
    });
    settle(page.cx);
    page.press("m");
    page.press(&secondary("enter"));
    let (method, ..) = page.merged().unwrap();
    assert_eq!(method, MergeMethod::MergeCommit);
    assert_eq!(page.forge.merges().len(), 2);
}

#[gpui::test]
fn a_message_nobody_changed_follows_the_forge_s(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    page.press("tab");
    page.overwrite("Mine");
    page.press("escape");
    let mut renamed = page.pull.clone();
    renamed.title = "Hold every boat".into();
    page.forge.serve(PullRequests {
        me: "vera".into(),
        open: vec![renamed],
        unread: Default::default(),
    });
    page.press("m");
    let messages = |page: &mut Shown| {
        page.view().read_with(page.cx, |view, cx| {
            let form = view.merging_form().unwrap();
            let messages = form.messages.iter().map(|it| it.written(cx));
            let messages = messages.map(|it| [it.title, it.body].join("\n"));
            messages.collect::<Vec<_>>()
        })
    };
    let [squash, merge_commit, _] = messages(&mut page).try_into().unwrap();
    assert!(!squash.contains("Hold every boat"), "it was changed");
    assert!(merge_commit.contains("Hold every boat"));
}

#[gpui::test]
fn it_waits_for_what_s_in_the_way(cx: &mut TestAppContext) {
    let blocked =
        |full: &mut PullRequest| full.mergeable = Some(Mergeable::Blocked(Block::Checks(3)));
    let mut page = Shown::with(blocked, cx);
    page.click("button:Merge");
    assert!(!page.has("merge-form"), "the button is off");
    page.press("m");
    assert!(page.has("merge-form"), "it says why");
    page.press(&secondary("enter"));
    assert!(page.has("button:Merge") && !page.has("button:Try again"));
}

#[gpui::test]
fn commits_you_haven_t_seen_don_t_merge(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    reading::push(
        &page.git,
        &page.forge,
        &page.repository,
        &page.pull,
        |_, _| {},
    );
    page.press("m");
    page.press(&secondary("enter"));
    assert!(!page.has("button:Try again"), "it was asked for");
    page.click("button:Show it");
    assert!(!page.has("merge-form"));
    page.press("m");
    page.press(&secondary("enter"));
    assert!(page.merged().is_some());
}

#[gpui::test]
fn one_that_failed_says_why_until_it_merges(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.lose_writes();
    page.press("m");
    page.press(&secondary("enter"));
    assert!(page.has("merge-form") && page.has("button:Try again"));
    assert!(!page.has("not-changed"), "the form says it");
    assert_eq!(page.toasts(), []);
    page.press("escape");
    assert!(page.has("not-changed"));
    page.forge.fail_writes(None);
    page.press("m");
    page.press(&secondary("enter"));
    assert!(page.has("stands:Merged"));
}

#[gpui::test]
fn one_the_forge_merged_without_an_answer_is_merged(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.press("m");
    page.press(&secondary("enter"));
    assert!(page.has("stands:Merged") && !page.has("not-changed"));
}

#[gpui::test]
fn the_form_can_be_put_away_while_it_merges(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let hold = page.on_forge.update(page.cx, |pull, cx| pull.hold(cx));
    page.press("m");
    page.press(&secondary("enter"));
    page.click("button:Close");
    assert!(!page.has("merge-form") && page.has("busy:Merging"));
    drop(hold);
    settle(page.cx);
    assert!(page.has("stands:Merged"));
    let merged = format!("Merged #{}", page.pull.number);
    assert_eq!(page.toasts(), [(Severity::Success, merged.into())]);
}

#[gpui::test]
fn one_that_fails_once_the_form_is_put_away_is_toasted(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.forge.fail_writes(Some(WriteProblem::Gone));
    let hold = page.on_forge.update(page.cx, |pull, cx| pull.hold(cx));
    page.press("m");
    page.press(&secondary("enter"));
    page.press("escape");
    drop(hold);
    settle(page.cx);
    let failed = format!("Couldn't merge #{}", page.pull.number);
    assert_eq!(page.toasts(), [(Severity::Error, failed.into())]);
}

#[gpui::test]
fn one_that_merges_with_its_window_in_the_background_is_toasted(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let hold = page.on_forge.update(page.cx, |pull, cx| pull.hold(cx));
    page.press("m");
    page.press(&secondary("enter"));
    page.cx.deactivate_window();
    settle(page.cx);
    drop(hold);
    settle(page.cx);
    let merged = format!("Merged #{}", page.pull.number);
    assert_eq!(page.toasts(), [(Severity::Success, merged.into())]);
}

/// The forge refuses it, since someone else closed it after the form last read it.
#[gpui::test]
fn one_that_was_closed_didn_t_merge(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    page.forge
        .change_state(&page.pull.id, StateChange::Close)
        .unwrap();
    page.press(&secondary("enter"));
    assert!(!page.has("merge-form") && page.has("stands:Closed"));
    assert!(page.has("not-changed"), "the page says it");
    assert_eq!(page.toasts(), []);
}

#[gpui::test]
fn one_that_was_closed_once_the_form_is_put_away_is_toasted(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let hold = page.on_forge.update(page.cx, |pull, cx| pull.hold(cx));
    page.press("m");
    page.press(&secondary("enter"));
    page.press("escape");
    page.forge
        .change_state(&page.pull.id, StateChange::Close)
        .unwrap();
    drop(hold);
    settle(page.cx);
    let failed = format!("Couldn't merge #{}", page.pull.number);
    assert_eq!(page.toasts(), [(Severity::Error, failed.into())]);
}

/// The forge's next read can still have it open.
#[gpui::test]
fn one_that_just_merged_isn_t_asked_for_again(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    page.press(&secondary("enter"));
    page.forge.serve(PullRequests {
        me: "vera".into(),
        open: vec![page.pull.clone()],
        unread: Default::default(),
    });
    page.read_again();
    assert!(page.has("button:Merged"));
    page.press(&secondary("enter"));
    assert_eq!(page.forge.merges().len(), 1);
}

#[gpui::test]
fn it_closes_once_someone_else_closed_the_pull_request(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    let id = page.pull.id.clone();
    page.forge.change_state(&id, StateChange::Close).unwrap();
    page.read_again();
    assert!(!page.has("merge-form"));
    page.press("?");
    assert!(page.has("key-list"));
}

#[gpui::test]
fn only_one_form_is_open_at_a_time(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.cx.simulate_resize(size(px(1800.), px(900.)));
    page.press("m");
    page.click("button:Submit review");
    assert!(page.has("review-form") && !page.has("merge-form"));
    page.click("button:Merge");
    assert!(page.has("merge-form") && !page.has("review-form"));
}

#[gpui::test]
fn a_file_can_be_on_the_page(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space");
    page.press("m");
    assert!(page.has("merge-form"));
}

#[gpui::test]
fn those_who_can_t_merge_aren_t_offered_it(cx: &mut TestAppContext) {
    let mut page = Shown::with(|full| full.mergeable = None, cx);
    assert!(page.has("button:Convert to draft"));
    page.press("m");
    assert!(!page.has("merge-form"));
}

#[gpui::test]
fn a_stack_merges_from_the_lowest_and_then_offers_the_next(cx: &mut TestAppContext) {
    let mut page = Shown::with(pull_requests::stack, cx);
    page.press("m");
    assert!(page.has("merges:412") && page.has("merges:418"));
    assert!(!page.has("merges:421"));
    page.press(&secondary("enter"));
    assert!(page.has("button:Merged") && page.has("merges:412"));
    page.wait_until_said();
    let full = page.read_there();
    let is_open = |number| {
        let pull = full.stack.iter().find(|pull| pull.number == number);
        pull.unwrap().state == PullRequestState::Open
    };
    assert!(!is_open(412) && is_open(421));
    let view = page.view();
    let mut events = page.cx.events::<ReadingEvent, _>(&view);
    page.click("button:Open #421");
    let opened = std::iter::from_fn(|| events.try_recv().ok());
    let mut opened = opened.filter_map(|event| match event {
        ReadingEvent::OpenStacked(pull) => Some(pull.number),
        _ => None,
    });
    assert_eq!(opened.next(), Some(421));
}

#[gpui::test]
fn a_closed_one_isn_t_listed_with_those_that_merge(cx: &mut TestAppContext) {
    let closed = |full: &mut PullRequest| {
        pull_requests::stack(full);
        let mut under = full.stack.iter_mut();
        let closed = under.find(|pull| pull.number == 412);
        closed.unwrap().state = PullRequestState::Closed;
    };
    let mut page = Shown::with(closed, cx);
    page.press("m");
    assert!(page.has("merges:415") && !page.has("merges:412"));
}

#[gpui::test]
fn it_opens_while_the_forge_can_t_be_reached(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.cx.simulate_resize(size(px(500.), px(400.)));
    page.forge.fail(Some(ForgeProblem::Offline));
    page.press("m");
    page.press(&secondary("enter"));
    assert!(page.has("button:Try again"));
}

/// GitHub names at most 100 of them.
#[test]
fn more_commits_than_the_forge_names_aren_t_counted() {
    let mut full = pull_requests::unsaid(pull_requests::busy().open.remove(0));
    let mut says = |commits: usize| {
        let commit = CommitOnForge {
            sha: "bead".into(),
            author: "ragna".into(),
        };
        full.commits = vec![commit; commits];
        makes(&full, 1, MergeMethod::Squash)
    };
    assert!(says(99).contains("99"));
    assert!(!says(100).contains("100"));
}

#[gpui::test]
fn it_only_merges_into_the_branch_the_form_named(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    let mut moved = page.pull.clone();
    moved.base = "release".into();
    page.forge.serve(PullRequests {
        me: "vera".into(),
        open: vec![moved],
        unread: Default::default(),
    });
    page.press(&secondary("enter"));
    assert_eq!(page.merged(), None);
    assert!(page.has("button:Try again"));
    // It names the new one by now.
    page.press(&secondary("enter"));
    assert!(page.has("stands:Merged"));
}

#[gpui::test]
fn commits_you_haven_t_seen_don_t_merge_without_files_either(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.close();
    page.git.fail(Some(FailingRead::NoGit));
    page.open();
    let push = |page: &Shown| {
        let (git, forge, repository) = (&page.git, &page.forge, &page.repository);
        reading::push(git, forge, repository, &page.pull, |_, _| {});
    };
    push(&page);
    page.press("m");
    page.press(&secondary("enter"));
    assert_eq!(page.merged(), None);
    page.click("button:Show it");
    page.press("m");
    page.press(&secondary("enter"));
    assert!(page.has("stands:Merged"));
}

#[gpui::test]
fn why_newer_commits_kept_it_from_merging_goes_once_they_re_shown(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    let (git, forge, repository) = (&page.git, &page.forge, &page.repository);
    reading::push(git, forge, repository, &page.pull, |_, _| {});
    page.press(&secondary("enter"));
    assert!(page.has("button:Try again"));
    page.click("button:Show it");
    assert!(!page.has("not-changed"));
    page.press("m");
    assert!(page.has("button:Merge") && !page.has("button:Try again"));
}

#[gpui::test]
fn another_change_that_failed_is_said_beside_the_form(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    page.forge.fail_writes(Some(WriteProblem::Gone));
    let view = page.view();
    view.update(page.cx, |view, cx| {
        view.change_state_now(StateChange::ConvertToDraft, cx)
    });
    settle(page.cx);
    assert!(page.has("merge-form") && page.has("not-changed"));
}

#[gpui::test]
fn why_something_else_failed_stays_once_newer_commits_are_shown(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.lose_writes();
    let (git, forge, repository) = (&page.git, &page.forge, &page.repository);
    page.pull = reading::push(git, forge, repository, &page.pull, |_, _| {});
    page.press(&secondary("enter"));
    page.click("button:Show it");
    assert!(!page.has("new-commits") && page.has("not-changed"));

    let refused = WriteProblem::Gone;
    page.forge.fail_writes(Some(refused));
    let (git, forge, repository) = (&page.git, &page.forge, &page.repository);
    reading::push(git, forge, repository, &page.pull, |_, _| {});
    let view = page.view();
    view.update(page.cx, |view, cx| {
        view.change_state_now(StateChange::ConvertToDraft, cx)
    });
    settle(page.cx);
    page.click("button:Show it");
    assert!(!page.has("new-commits") && page.has("not-changed"));
}

#[gpui::test]
fn with_no_way_to_merge_the_form_only_says_why(cx: &mut TestAppContext) {
    let no_way = |full: &mut PullRequest| {
        full.ways.clear();
        full.mergeable = Some(Mergeable::Blocked(Block::NoWay));
    };
    let mut page = Shown::with(no_way, cx);
    assert!(page.has("stands:Can't merge yet") && page.has("button:Merge"));
    page.press("m");
    assert!(page.has("merge-form") && !page.has("message:Title"));
    page.press(&secondary("enter"));
    page.press("escape");
    assert!(!page.has("merge-form") && !page.has("not-changed"));
}

fn with_queue(full: &mut PullRequest) {
    full.queue = Some(MergeQueue::default());
}

#[gpui::test]
fn the_queue_takes_it_without_a_method_or_a_message_and_gives_it_back(cx: &mut TestAppContext) {
    let mut page = Shown::with(with_queue, cx);
    page.press("m");
    assert!(!page.has("segment:Squash") && !page.has("message:Title"));
    page.press(&secondary("enter"));
    assert!(page.has("stands:In the merge queue") && page.has("button:Queued"));
    assert!(page.read_there().queued().is_some());
    assert_eq!(page.merged(), None);
    page.press("escape");
    page.press("m");
    assert!(!page.has("merge-form"), "it's in there already");
    page.click("button:Leave the queue");
    assert!(page.has("stands:Ready to merge") && page.has("button:Merge"));
}

#[gpui::test]
fn a_form_put_away_as_it_says_queued_starts_over(cx: &mut TestAppContext) {
    let mut page = Shown::with(with_queue, cx);
    page.press("m");
    page.press(&secondary("enter"));
    assert!(page.has("button:Queued"));
    page.cx.simulate_keystrokes("escape");
    page.on_forge.update(page.cx, |pull, cx| {
        pull.change_state(StateChange::LeaveQueue, cx)
    });
    page.cx.run_until_parked();
    page.press("m");
    assert!(page.has("merge-form") && !page.has("button:Queued"));
}

#[gpui::test]
fn the_form_for_the_queue_has_the_keyboard_until_it_s_put_away(cx: &mut TestAppContext) {
    let mut page = Shown::with(with_queue, cx);
    page.press("m");
    page.press("tab escape");
    assert!(!page.has("merge-form"));
    page.press("?");
    assert!(page.has("key-list"));
}

#[gpui::test]
fn one_the_queue_didn_t_take_says_why_in_the_form(cx: &mut TestAppContext) {
    let mut page = Shown::with(with_queue, cx);
    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.forge.lose_writes();
    page.press("m");
    page.press(&secondary("enter"));
    assert!(page.has("button:Try again") && !page.has("not-changed"));
    page.press("escape");
    assert!(page.has("not-changed"));
}

/// One with a rule against each way still goes through its queue.
#[gpui::test]
fn the_queue_needs_no_way_to_merge(cx: &mut TestAppContext) {
    let no_ways = |full: &mut PullRequest| {
        with_queue(full);
        full.ways.clear();
    };
    let mut page = Shown::with(no_ways, cx);
    page.click("button:Merge");
    page.press(&secondary("enter"));
    assert!(page.has("stands:In the merge queue"));
}

#[gpui::test]
fn it_only_goes_the_way_the_form_said(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("m");
    page.forge.add_queue(&page.repository, page.pull.number);
    page.press(&secondary("enter"));
    assert_eq!(page.merged(), None);
    assert!(page.has("button:Try again") && !page.has("message:Title"));
    page.press(&secondary("enter"));
    assert!(page.has("stands:In the merge queue"));
}
