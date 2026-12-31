use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui::TestAppContext;
use model::{
    DropReason, ForgeBackend as _, ForgeCli, ForgeProblem, MergeQueue, Mergeable, StateChange,
    TokenSource,
    fixtures::{
        FakeForge, TARKKA, TARKKA_ROOT, as_of,
        pull_requests::{busy, unsaid},
    },
};

use crate::driver::{App, Area, Key, Window};

fn shows_the_list(window: &mut Window) -> bool {
    let newest = busy().open.into_iter().max_by_key(|pull| pull.updated);
    window.shows(&format!("pull:{}", newest.expect("some are open").number))
}

#[gpui::test]
fn without_a_forge_pull_requests_answers_with_a_notice(cx: &mut TestAppContext) {
    let mut window = App::new(cx).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    assert!(window.shows("notice-tooltip:This panel isn't wired up yet"));
    assert!(window.shows("row:README.md"), "the Files panel went away");
}

#[gpui::test]
fn another_worktree_shows_the_list_the_last_one_read(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let mut window = App::new(cx).with_forge(forge.clone()).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    assert!(shows_the_list(&mut window));

    forge.fail(Some(ForgeProblem::Offline));
    window.pick_in_palette("worktree:fuzzy-ranking");
    assert!(shows_the_list(&mut window));
}

#[gpui::test]
fn a_saved_filter_shows_in_another_worktree(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let mut window = App::new(cx).with_forge(forge).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    window.click("filter:Folder");
    window.click("menu-item:berths");
    window.click("button:Save as filter");
    window.pick_in_palette("worktree:fuzzy-ranking");
    assert!(window.shows("row:berths"));
}

/// A window on the pull requests, with a shell, while the forge fails with `problem`.
fn stopped_by(problem: ForgeProblem, cx: &mut TestAppContext) -> (App, Window, Arc<FakeForge>) {
    let forge = Arc::new(FakeForge::default());
    forge.fail(Some(problem));
    let mut app = App::new(cx).with_shell().with_forge(forge.clone());
    let mut window = app.open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    (app, window, forge)
}

const SIGNED_OUT: ForgeProblem = ForgeProblem::NoToken {
    cli: ForgeCli::Installed,
};

#[gpui::test]
fn the_list_loads_once_signing_in_in_a_terminal_works(cx: &mut TestAppContext) {
    let (app, mut window, forge) = stopped_by(SIGNED_OUT, cx);
    window.click("button:Run in terminal");
    assert!(window.shows("row:README.md"), "Files isn't showing");
    assert!(window.shows("tab:gh auth login"));
    assert!(window.focus_is_in(Area::Terminal));
    let screens = app.terminal_screens(TARKKA_ROOT).concat();
    assert!(screens.contains("Press Enter"), "{screens}");

    forge.fail(None);
    window.press(Key::Confirm);
    window.click("button:Back to pull requests");
    assert!(shows_the_list(&mut window));
}

#[gpui::test]
fn a_sign_in_left_halfway_is_there_to_go_back_to(cx: &mut TestAppContext) {
    let (_, mut window, _) = stopped_by(SIGNED_OUT, cx);
    window.click("button:Run in terminal");
    window.click("button:Back to pull requests");
    assert!(!window.shows("button:Run in terminal"), "it can run twice");
    window.click("button:Show terminal");
    assert!(window.focus_is_in(Area::Terminal));
    assert!(!window.shows("button:Run again"), "it still runs");

    window.press(Key::Interrupt);
    window.click("button:Run again");
    assert!(!window.shows("button:Run again"), "it didn't start over");
    window.press(Key::Interrupt);
    window.click("button:Back to pull requests");
    assert!(window.shows("button:Run in terminal"));
}

#[gpui::test]
fn the_list_is_read_when_the_command_ends_behind_it(cx: &mut TestAppContext) {
    let (mut app, mut window, forge) = stopped_by(SIGNED_OUT, cx);
    window.click("button:Run in terminal");
    window.click("button:Back to pull requests");
    forge.fail(None);
    app.type_behind(TARKKA_ROOT, "\r");
    assert!(shows_the_list(&mut window));
}

#[gpui::test]
fn installing_the_cli_goes_on_to_signing_in(cx: &mut TestAppContext) {
    let install = Some("brew install gh");
    let cli = ForgeCli::Missing { install };
    let (_, mut window, _) = stopped_by(ForgeProblem::NoToken { cli }, cx);
    window.click("button:Install");
    assert!(window.shows("tab:brew install gh"));
    window.click("button:Run in terminal");
    assert!(window.shows("tab:gh auth login"));
    assert!(!window.shows("tab:brew install gh"), "it's done with");
}

#[gpui::test]
fn signing_in_from_a_pull_request_comes_back_to_it(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let mut app = App::new(cx).with_shell().with_forge(forge.clone());
    let mut window = app.open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    forge.fail(Some(SIGNED_OUT));
    window.click("pull:913");
    window.click("button:Run in terminal");
    window.click("button:Back to pull requests");
    assert!(window.shows("back:All open"), "it went to the list");
    window.click("button:Show terminal");

    forge.fail(None);
    window.press(Key::Confirm);
    window.click("button:Back to pull requests");
    assert!(window.shows("back:All open"), "it went to the list");
    assert!(window.shows("button:Comments 0"), "its files never came");
}

#[gpui::test]
fn an_open_pull_request_is_read_by_itself_once_a_limit_ends(cx: &mut TestAppContext) {
    let (mut window, forge) = listing(cx);
    forge.fail(Some(limited()));
    window.click("pull:913");
    assert!(!window.shows("button:Comments 0"));
    forge.fail(None);
    window.wait(Duration::from_secs(60));
    assert!(window.shows("button:Comments 0"), "its files never came");
}

#[gpui::test]
fn each_problem_offers_only_what_can_solve_it(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let mut app = App::new(cx).with_shell().with_forge(forge.clone());
    let mut window = app.open(TARKKA);
    window.activate();
    let gh_token = TokenSource::Variable("GH_TOKEN");
    let hidden = |token| ForgeProblem::Hidden {
        me: "vera".into(),
        token,
    };
    let missing = |install| ForgeProblem::NoToken {
        cli: ForgeCli::Missing { install },
    };
    let outdated = |update| ForgeProblem::NoToken {
        cli: ForgeCli::Outdated {
            needs: "2.17",
            update,
        },
    };
    let sign_in = Some("gh auth login");
    for (problem, command, again) in [
        (
            missing(Some("brew install gh")),
            Some("brew install gh"),
            false,
        ),
        (missing(None), None, false),
        (
            outdated(Some("brew upgrade gh")),
            Some("brew upgrade gh"),
            false,
        ),
        (outdated(None), None, false),
        (ForgeProblem::Refused { token: gh_token }, None, false),
        (
            ForgeProblem::Refused {
                token: TokenSource::Cli,
            },
            sign_in,
            false,
        ),
        (hidden(gh_token), None, true),
        (hidden(TokenSource::Cli), sign_in, true),
        (ForgeProblem::Offline, None, true),
    ] {
        forge.fail(Some(problem.clone()));
        window.click("rail:Files");
        window.click("rail:Pull requests");
        let runs = ["Run in terminal", "Install", "Update"];
        let runs = (runs.iter()).any(|label| window.shows(&format!("button:{label}")));
        assert_eq!(runs, command.is_some(), "{problem:?}");
        if let Some(command) = command {
            assert!(window.shows(&format!("command:{command}")), "{problem:?}");
        }
        assert_eq!(window.shows("icon-button:Try again"), again, "{problem:?}");
    }
}

/// Waiting moves timers but not the clock, so the limit has ended by it already.
fn limited() -> ForgeProblem {
    ForgeProblem::RateLimited {
        until: SystemTime::UNIX_EPOCH,
        me: Some("vera".into()),
    }
}

#[gpui::test]
fn the_list_is_read_by_itself_once_a_limit_ends(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    forge.fail(Some(limited()));
    let mut window = App::new(cx).with_forge(forge.clone()).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    assert!(!window.shows("icon-button:Try again"));
    forge.fail(None);
    window.wait(Duration::from_secs(59));
    assert!(!shows_the_list(&mut window), "it asked again too soon");
    window.wait(Duration::from_secs(1));
    assert!(shows_the_list(&mut window));
}

/// A window on the list, with the forge it's read from.
fn listing(cx: &mut TestAppContext) -> (Window, Arc<FakeForge>) {
    let forge = Arc::new(FakeForge::default());
    let mut window = App::new(cx).with_forge(forge.clone()).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    (window, forge)
}

#[gpui::test]
fn a_pull_request_opens_in_place_of_the_list_which_comes_back_as_it_was(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("filter:Folder");
    window.click("menu-item:berths");
    window.click("button:Save as filter");
    window.press(Key::Dismiss);
    let row = "pull:884";
    window.scroll(row, 4.);
    let before = window.bounds(row);
    window.click(row);
    assert!(window.shows("back:berths"));
    assert!(window.shows("rail-selected:Pull requests"));
    assert!(window.shows("button:Comments 0"), "its files never came");
    assert!(!window.shows(row) && !window.shows("row:berths"));

    window.press(Key::Dismiss);
    assert_eq!(window.bounds(row), before);
    assert!(window.shows("row:berths"));
}

#[gpui::test]
fn a_pull_request_lists_its_files_as_a_tree_until_a_layout_is_picked(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("rail:Changes");
    assert!(window.shows("selected:Flat"));
    window.click("rail:Pull requests");
    window.click("pull:913");
    assert!(window.shows("selected:Tree"));

    window.click("segment:Flat");
    assert!(window.shows("selected:Flat"));
    window.press(Key::Dismiss);
    window.click("pull:884");
    assert!(window.shows("selected:Flat"));
}

#[gpui::test]
fn an_open_pull_request_waits_behind_another_panel(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("pull:913");
    assert!(window.shows("row-selected:Overview"));
    window.press(Key::StepForward);
    assert!(window.shows("row-selected:Cargo.toml"));
    window.click("rail:Files");
    assert!(window.shows("row:README.md") && !window.shows("back:All open"));
    window.click("rail:Pull requests");
    assert!(window.shows("row-selected:Cargo.toml"));

    window.click("rail:Pull requests");
    assert!(shows_the_list(&mut window));
}

#[gpui::test]
fn a_comment_on_a_pull_request_outlives_its_page(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("pull:913");
    window.press(Key::StepForward);
    window.type_text("c");
    window.type_text("Why this one?");
    window.press(Key::Commit);
    window.press(Key::Dismiss);
    window.click("pull:884");
    assert!(window.shows("button:Comments 0"));
    window.press(Key::Dismiss);

    window.pick_in_palette("worktree:fuzzy-ranking");
    window.click("pull:913");
    window.click("button:Comments 1");
    window.click("button:Copy 1 as prompt");
    assert!(window.clipboard().unwrap().contains("Why this one?"));
}

#[gpui::test]
fn opening_a_pull_request_waits_for_trust_since_it_downloads(cx: &mut TestAppContext) {
    let mut app = App::new(cx).with_forge(Arc::new(FakeForge::default()));
    let mut window = app.open(TARKKA);
    window.activate();
    app.trust_none();
    window.press(Key::Dismiss);
    window.click("rail:Pull requests");
    window.click("pull:913");
    assert!(window.shows("trust-repository"));
    assert!(!window.shows("back:All open"));
    window.click("trust-repository");
    assert!(window.shows("back:All open"));
    assert!(window.shows("button:Comments 0"), "its files never came");
}

const TWO_BOATS: &str = "row-selected:Berths: Warn when two boats want the same one";
const SWAP: &str = "row-selected:Berths: Swap two bookings by dragging";

#[gpui::test]
fn a_stack_lists_the_ones_that_merged_too_which_can_be_read(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("pull:891");
    assert!(window.shows(TWO_BOATS) && window.shows("stack-place:4/6"));
    window.click("row:Berths: Name every berth once");
    assert!(window.shows("stack-place:1/6"));
    assert!(window.shows("button:Comments 0"), "its files never came");
}

#[gpui::test]
fn the_keys_go_up_and_down_a_stack_and_stop_at_its_ends(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("pull:891");
    window.type_text("]");
    assert!(window.shows("stack-place:5/6"));
    window.type_text("]]");
    assert!(window.shows("stack-place:6/6") && window.shows(SWAP));
    window.type_text("[[[");
    assert!(window.shows("stack-place:3/6"));
    window.press(Key::Dismiss);
    assert!(window.shows("pull:891"), "one press leaves the whole stack");
}

#[gpui::test]
fn each_of_a_stack_comes_back_as_it_was_left(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("pull:891");
    window.press(Key::StepForward);
    assert!(window.shows("row-selected:Cargo.toml"));
    window.type_text("]");
    assert!(window.shows("row-selected:Overview"), "it's new here");
    window.type_text("[");
    assert!(window.shows("row-selected:Cargo.toml"));
}

#[gpui::test]
fn the_one_on_the_page_is_in_view_after_going_back_to_it(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("pull:891");
    window.resize(1200., 420.);
    window.type_text("[[[");
    window.type_text("]]]");
    let row = window.bounds(TWO_BOATS);
    let list = window.bounds("stack");
    assert!(
        row.top() >= list.top() && row.bottom() <= list.bottom(),
        "{row:?} isn't in {list:?}"
    );
}

#[gpui::test]
fn one_gone_back_to_in_a_stack_is_read_by_itself_once_a_limit_ends(cx: &mut TestAppContext) {
    let forge = Arc::new(FakeForge::default());
    let mut app = App::new(cx).with_forge(forge.clone());
    app.set_time(as_of());
    let mut window = app.open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    let minute = Duration::from_secs(60);
    let until = as_of() + minute;
    forge.fail(Some(ForgeProblem::RateLimited { until, me: None }));
    window.click("pull:891");
    forge.fail(None);
    window.type_text("]");
    window.type_text("[");
    assert!(!window.shows("button:Comments 0"), "the limit hasn't ended");
    app.set_time(until);
    window.wait(minute);
    assert!(window.shows("button:Comments 0"), "its files never came");
}

#[gpui::test]
fn closing_one_takes_it_off_the_list_and_tells_the_rest_of_its_stack(cx: &mut TestAppContext) {
    let (mut window, _) = listing(cx);
    window.click("pull:891");
    // The second time, the one above has just caught up.
    window.type_text("][][");
    window.click("more-actions");
    window.click("menu-item:Close");
    window.press(Key::Confirm);
    assert!(!window.shows("stands:Closed"), "Enter alone closed it");
    window.press(Key::ConfirmSecondary);
    assert!(window.shows("stands:Closed"));
    window.type_text("]");
    assert!(
        window.shows("stacked-Closed:891"),
        "the one above still has it open"
    );
    window.type_text("[");
    window.press(Key::Dismiss);
    assert!(!window.shows("pull:891"), "the list still has it");
}

#[gpui::test]
fn each_time_it_opens_it_looks_again_until_github_knows(cx: &mut TestAppContext) {
    let mut open = busy().open.into_iter();
    let mut full = unsaid(open.find(|pull| pull.number == 913).unwrap());
    full.mergeable = Some(Mergeable::Unknown);
    let id = full.pull.id.clone();
    let forge = Arc::new(FakeForge::of(full));
    let mut window = App::new(cx).with_forge(forge.clone()).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    window.click("pull:913");
    let until_it_gave_up = Duration::from_secs(20);
    window.wait(until_it_gave_up);
    window.press(Key::Dismiss);

    window.click("pull:913");
    forge
        .change_state(&id, StateChange::ConvertToDraft)
        .unwrap();
    assert!(window.shows("stands:Open"));
    window.wait(until_it_gave_up);
    assert!(window.shows("stands:Draft"));
}

#[gpui::test]
fn one_you_queued_tells_you_when_it_s_dropped_wherever_you_are(cx: &mut TestAppContext) {
    let mut open = busy().open.into_iter();
    let mut full = unsaid(open.find(|pull| pull.number == 913).unwrap());
    full.mergeable = Some(Mergeable::Ready);
    full.queue = Some(MergeQueue::default());
    let forge = Arc::new(FakeForge::of(full));
    let mut window = App::new(cx).with_forge(forge.clone()).open(TARKKA);
    window.activate();
    window.click("rail:Pull requests");
    window.click("pull:913");
    window.click("button:Merge");
    window.press(Key::ConfirmSecondary);
    assert!(window.shows("stands:In the merge queue"));
    window.press(Key::Dismiss);
    window.click("rail:Files");

    forge.drop_from_queue(913, DropReason::ChecksFailed);
    assert!(!window.shows("toast"));
    window.wait(Duration::from_secs(60));
    assert!(window.shows("toast"));
}
