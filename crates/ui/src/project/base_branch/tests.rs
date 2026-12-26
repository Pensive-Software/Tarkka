use std::path::Path;

use gpui::{AppContext as _, TestAppContext};
use model::fixtures::{self, TARKKA, TARKKA_ROOT};

use super::*;

#[gpui::test]
fn picking_a_branch_reads_the_projects_changes_against_it(cx: &mut TestAppContext) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    cx.update(|cx| {
        crate::declare_settings(cx);
        follow_base_branches(projects.clone(), cx);
    });
    let base = |cx: &mut TestAppContext| {
        cx.run_until_parked_with_frame();
        projects.read_with(cx, |projects, cx| {
            let changes = projects.changes(Path::new(TARKKA_ROOT), cx).unwrap();
            changes.base.as_ref().map(|base| base.branch.to_string())
        })
    };
    assert_eq!(base(cx).as_deref(), Some("master"));
    let project = Scope::Project(TARKKA);
    let pick = |branch: Option<&str>, cx: &mut TestAppContext| {
        cx.update(|cx| {
            let choices = choices(project, cx);
            let wanted = branch.map(SharedString::from);
            let index = choices.iter().position(|it| it.value == wanted).unwrap();
            BASE_BRANCH.choose(index, project.into(), cx);
        });
    };
    // Checked out in the root, so it has no base of its own.
    pick(Some("feat/command-palette"), cx);
    assert_eq!(base(cx), None);
    cx.update(|cx| {
        let source = cx.global::<Settings>().project_source(TARKKA).unwrap();
        assert!(source.contains("base_branch"), "{source}");
    });
    pick(None, cx);
    assert_eq!(base(cx).as_deref(), Some("master"));
}
