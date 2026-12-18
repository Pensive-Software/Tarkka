// Planted test for the audit-tests eval. It never joins the test suite.
// It would go in the `tests` module of crates/model/src/projects/recent.rs, using its helpers.

#[gpui::test]
async fn showing_a_project_again_keeps_one_entry_for_its_root(cx: &mut TestAppContext) {
    let recent = Arc::new(FakeRecent::new(vec![
        remembered("~/Projects/tarkka", "~/Projects/tarkka", 100),
        remembered("~/code/harbor", "~/code/harbor", 200),
    ]));
    let (projects, _) = launch(&recent, &[], cx).await;
    let tarkka = id(&projects, "~/Projects/tarkka", cx);
    for worktree in ["~/Projects/tarkka-wt/palette-scopes", "~/Projects/tarkka"] {
        projects.update(cx, |projects, cx| projects.shown(tarkka, worktree.into(), cx));
    }
    cx.run_until_parked();
    assert_eq!(
        roots(&recent),
        [PathBuf::from("~/Projects/tarkka"), "~/code/harbor".into()]
    );
}
