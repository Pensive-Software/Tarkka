use std::sync::Arc;

use gpui::{AppContext as _, TestAppContext};
use model::fixtures::{FakeConfig, TARKKA, TARKKA_ROOT};

use super::*;

/// The sample projects and the config files, kept in step as the app keeps them.
fn synced(
    config: &Arc<FakeConfig>,
    cx: &mut TestAppContext,
) -> (Entity<Projects>, Entity<ConfigFiles>) {
    let projects = cx.new(|cx| model::fixtures::projects(cx));
    let files = cx.new(|_| ConfigFiles::new(config.clone()));
    cx.update(|cx| init(files.clone(), projects.clone(), cx));
    files.update(cx, |files, cx| files.load(cx));
    cx.run_until_parked();
    (projects, files)
}

fn tarkka_trusted() -> TrustedRepositories {
    TrustedRepositories::new([(TARKKA_ROOT, model::fixtures::trust_key(TARKKA_ROOT))])
}

fn trusts_tarkka(projects: &Entity<Projects>, cx: &TestAppContext) -> Option<bool> {
    projects.read_with(cx, |projects, _| projects.trusts(TARKKA))
}

#[gpui::test]
fn only_what_the_file_lists_is_trusted(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::default());
    let (projects, files) = synced(&config, cx);
    assert_eq!(trusts_tarkka(&projects, cx), Some(false));

    config.edit_trusted(&tarkka_trusted().to_text());
    files.update(cx, |files, cx| files.reload(cx));
    cx.run_until_parked();
    assert_eq!(trusts_tarkka(&projects, cx), Some(true));
}

#[gpui::test]
async fn trusting_a_repository_saves_the_file(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::default());
    let (projects, _files) = synced(&config, cx);
    let trust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, true, cx));
    trust.await.unwrap();
    cx.run_until_parked();
    let saved = TrustedRepositories::parse(&config.trusted()).unwrap();
    assert_eq!(saved, tarkka_trusted());
}

#[gpui::test]
fn a_file_that_doesnt_parse_trusts_nothing(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::default());
    config.edit_trusted("repositories = [");
    let (projects, _files) = synced(&config, cx);
    assert_eq!(trusts_tarkka(&projects, cx), Some(false));
}
