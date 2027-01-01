use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use gpui::{AppContext as _, TestAppContext};
use model::{
    FileKey, LanguageServerBackend, ProgressSender, ServerOptions, ServerProvider, Source,
    Starting,
    fixtures::{FakeConfig, FakeLanguageServers, SYNTAX_SAMPLE, TARKKA, TARKKA_ROOT},
};

use super::*;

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

/// The fake's servers, noting which start.
#[derive(Debug, Default)]
struct Started(Mutex<Vec<String>>);

impl LanguageServerBackend for Started {
    fn providers(&self) -> Vec<ServerProvider> {
        FakeLanguageServers.providers()
    }

    fn start(
        &self,
        worktree: &Path,
        provider: &str,
        options: &ServerOptions,
        progress: ProgressSender,
    ) -> Starting {
        self.0.lock().unwrap().push(provider.into());
        FakeLanguageServers.start(worktree, provider, options, progress)
    }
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

#[gpui::test]
async fn trust_read_with_the_settings_starts_only_the_servers_they_choose(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new(
        "[plugins]\nsample-jdtls.enabled = false\nsample-java-next.enabled = false\n",
        &[],
    ));
    config.edit_trusted(&tarkka_trusted().to_text());
    let projects = cx.new(|cx| model::fixtures::projects(cx));
    let servers = Arc::new(Started::default());
    projects.update(cx, |projects, cx| {
        projects.set_trusted_repositories(TrustedRepositories::default(), cx);
        projects.set_language_servers(servers.clone(), cx);
    });
    let key = FileKey {
        source: Source::Uncommitted,
        path: SYNTAX_SAMPLE.into(),
    };
    let open = projects.update(cx, |projects, cx| {
        projects.open_document(TARKKA_ROOT.into(), key, cx)
    });
    let _document = open.await.document().unwrap().clone();
    cx.update(|cx| {
        theme::init(cx);
        ui::init(cx);
        ui::declare_plugin_settings(servers.clone(), cx);
        crate::config_sync::init(config, projects.clone(), cx);
        ui::follow_language_servers(projects.clone(), cx);
    });
    cx.run_until_parked();
    assert_eq!(trusts_tarkka(&projects, cx), Some(true));
    assert_eq!(*servers.0.lock().unwrap(), [""; 0]);
}
