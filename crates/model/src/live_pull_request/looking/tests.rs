use gpui::TestAppContext;

use super::*;
use crate::{
    ForgeBackend as _, StateChange,
    fixtures::{FakeGit, reading::everyday_on_forge},
};

/// Whether a change that someone else made is heard of after `looks` that told nothing. The page closes
/// before that change, unless it `stays`.
fn hears_of_a_change_after(looks: usize, stays: bool, cx: &mut TestAppContext) -> bool {
    let git = FakeGit::default();
    let (summary, forge, pull) = cx.update(|cx| {
        let unknown = |full: &mut crate::PullRequest| full.mergeable = Some(Mergeable::Unknown);
        everyday_on_forge(&git, unknown, cx)
    });
    let page = pull.read_with(cx, |pull, _| pull.on_page());
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    for _ in 0..looks {
        cx.executor().advance_clock(LOOK_AGAIN_AFTER);
        cx.run_until_parked();
    }
    let page = stays.then_some(page);
    let draft = StateChange::ConvertToDraft;
    forge.change_state(&summary.id, draft).unwrap();
    cx.executor().advance_clock(LOOK_AGAIN_AFTER);
    cx.run_until_parked();
    drop(page);
    pull.read_with(cx, |pull, _| pull.known().pull().draft)
}

#[gpui::test]
fn it_looks_again_until_the_forge_knows_but_not_forever(cx: &mut TestAppContext) {
    assert!(hears_of_a_change_after(MOST_LOOKS - 1, true, cx));
    assert!(!hears_of_a_change_after(MOST_LOOKS, true, cx));
}

#[gpui::test]
fn it_stops_looking_once_no_page_shows_it(cx: &mut TestAppContext) {
    assert!(!hears_of_a_change_after(0, false, cx));
}
