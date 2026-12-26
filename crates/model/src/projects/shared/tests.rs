use gpui::{AppContext as _, TestAppContext};

use crate::{RunConfig, RunKind, fixtures};

#[gpui::test]
async fn run_configurations_are_saved_only_in_a_trusted_repository(cx: &mut TestAppContext) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    let docs = RunConfig {
        name: "docs".into(),
        command: "mdbook serve".into(),
        kind: RunKind::Project,
        script: None,
    };
    let save = |cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| {
            projects.set_run_configs(fixtures::TARKKA, vec![docs.clone()], None, cx)
        })
    };
    let saved = |cx: &mut TestAppContext| {
        projects.read_with(cx, |projects, _| {
            projects.run_configs(fixtures::TARKKA).to_vec()
        })
    };
    let before = saved(cx);
    projects
        .update(cx, |projects, cx| {
            projects.set_trust(fixtures::TARKKA, false, cx)
        })
        .await
        .unwrap();
    assert!(save(cx).await.is_err());
    assert_eq!(saved(cx), before);

    projects
        .update(cx, |projects, cx| {
            projects.set_trust(fixtures::TARKKA, true, cx)
        })
        .await
        .unwrap();
    save(cx).await.unwrap();
    assert_eq!(saved(cx), std::slice::from_ref(&docs));
}

#[gpui::test]
async fn adding_a_theme_never_replaces_one(cx: &mut TestAppContext) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    let mut add = |name: &str| {
        projects.update(cx, |projects, cx| {
            projects.add_theme(fixtures::TARKKA, name.into(), "# new".into(), cx)
        })
    };
    assert!(add("new").await.is_ok());
    assert!(add("new").await.is_err());
    assert!(add("team-dusk").await.is_err());
}
