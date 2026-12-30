use gpui::TestAppContext;

use super::*;
use crate::{
    ForgeBackend as _, StateChange,
    fixtures::{FakeGit, reading::everyday_on_forge},
};

/// Whether the page has heard of a change someone else made after `looks` that told nothing.
fn hears_of_a_change_after(looks: usize, cx: &mut TestAppContext) -> bool {
    let git = FakeGit::default();
    let (summary, forge, pull) = cx.update(|cx| {
        let unknown = |full: &mut crate::PullRequest| full.mergeable = Some(Mergeable::Unknown);
        everyday_on_forge(&git, unknown, cx)
    });
    pull.update(cx, |pull, cx| pull.read(cx)).detach();
    cx.run_until_parked();
    for _ in 0..looks {
        cx.executor().advance_clock(LOOK_AGAIN_AFTER);
        cx.run_until_parked();
    }
    let draft = StateChange::ConvertToDraft;
    forge.change_state(&summary.id, draft).unwrap();
    cx.executor().advance_clock(LOOK_AGAIN_AFTER);
    cx.run_until_parked();
    pull.read_with(cx, |pull, _| pull.known().pull().draft)
}

#[gpui::test]
fn it_looks_again_until_the_forge_knows_but_not_forever(cx: &mut TestAppContext) {
    assert!(hears_of_a_change_after(MOST_LOOKS - 1, cx));
    assert!(!hears_of_a_change_after(MOST_LOOKS, cx));
}
