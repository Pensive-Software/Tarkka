use gpui::TestAppContext;
use model::{
    Projects,
    fixtures::{self, TARKKA},
};

use crate::driver::App;

/// Stash, Pull and Pop show while nothing is conflicted, and leave once a conflict is, as after a
/// stash that popped with conflicts, since Git refuses each of them then.
#[gpui::test]
fn a_conflict_hides_what_git_would_refuse(cx: &mut TestAppContext) {
    let shown = |fixture: fn(&mut gpui::App) -> Projects, cx: &mut TestAppContext| {
        let mut window = App::on_fixture(fixture, cx).open(TARKKA);
        window.click("rail:Changes");
        ["Stash", "Pull", "Stashed(Pop)"].map(|control| window.shows(control))
    };
    let stashed = |cx: &mut gpui::App| fixtures::stashed_projects(|_| {}, cx);
    assert_eq!(shown(stashed, cx), [true; 3]);
    assert_eq!(shown(fixtures::stash_popped_projects, cx), [false; 3]);
}
