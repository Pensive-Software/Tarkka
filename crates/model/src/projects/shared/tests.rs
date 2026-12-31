use std::path::Path;

use gpui::{AppContext as _, TestAppContext};

use super::PROJECT_THEMES;
use crate::{PROJECT_FILE, RunConfig, RunKind, fixtures};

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

/// Harbor has neither file yet.
#[gpui::test]
async fn a_theme_and_a_project_file_that_are_new_are_listed(cx: &mut TestAppContext) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    let theme = Path::new(PROJECT_THEMES).join("new.toml");
    let listed = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        projects.read_with(cx, |projects, cx| {
            let root = Path::new(fixtures::HARBOR_ROOT);
            let files = projects.read_worktree(root, cx).unwrap().files().unwrap();
            [&theme, Path::new(PROJECT_FILE)].map(|path| files.lists(path))
        })
    };
    assert_eq!(listed(cx), [false, false]);

    let added = projects.update(cx, |projects, cx| {
        projects.add_theme(fixtures::HARBOR, "new".into(), "# new".into(), cx)
    });
    added.await.unwrap();
    assert_eq!(listed(cx), [true, false]);

    let trusted = projects.update(cx, |projects, cx| {
        projects.set_trust(fixtures::HARBOR, true, cx)
    });
    trusted.await.unwrap();
    let saved = projects.update(cx, |projects, cx| {
        projects.set_run_configs(fixtures::HARBOR, Vec::new(), None, cx)
    });
    saved.await.unwrap();
    assert_eq!(listed(cx), [true, true]);
}
