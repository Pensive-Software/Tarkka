use std::collections::BTreeSet;

use gpui::TestAppContext;
use model::OptionValue;
use model::fixtures::{FAKE_JAVA_SERVERS, FakeLanguageServers};

use super::*;

/// Starts following `backend`, once the settings in `source` are read.
fn started<B: LanguageServerBackend + 'static>(
    backend: B,
    source: &str,
    cx: &mut TestAppContext,
) -> Arc<B> {
    let backend = Arc::new(backend);
    cx.update(|cx| {
        declare_settings(backend.clone(), cx);
        assert_eq!(Settings::load(source, cx), Vec::<String>::new());
        start_plugins(cx);
    });
    cx.run_until_parked();
    backend
}

/// The keys listed in `scope`, each with its page.
fn listed(scope: Scope, cx: &TestAppContext) -> Vec<(&'static str, &'static str)> {
    cx.read(|cx| {
        let outline = crate::settings::outline_for_tests(scope, None, cx);
        let plugins = outline.iter().filter(|it| it.name == CATEGORY.name());
        let pages = plugins.flat_map(|category| &category.pages);
        let settings = pages.flat_map(|page| page.settings.iter().map(|it| (page.name, it.key())));
        settings.collect()
    })
}

fn choices(cx: &TestAppContext) -> model::ServerChoices {
    cx.read(|cx| {
        let pages = &cx.global::<Plugins>().pages;
        pages.server_choices(Scope::Everywhere, cx)
    })
}

const JAVA: &str = "Soopy Java";

#[gpui::test]
fn each_plugin_has_a_page_and_only_its_switch_is_a_projects_too(cx: &mut TestAppContext) {
    started(SamplePlugins::default(), "", cx);
    let switches = [
        ("Markdown lint", "plugins.markdown-lint.enabled"),
        (JAVA, "plugins.soopy-java.enabled"),
    ];
    let trusted = format!("plugins.soopy-java.trusted.{}", SamplePlugins::FINGERPRINT);
    assert_eq!(
        listed(Scope::Everywhere, cx),
        [
            switches[0],
            ("Markdown lint", "plugins.markdown-lint.use_own_copy"),
            switches[1],
            (JAVA, trusted.as_str()),
            (JAVA, "plugins.soopy-java.folders.jdks"),
            (JAVA, "plugins.soopy-java.folders.maven-repository"),
            (JAVA, "plugins.soopy-java.folders.gradle-caches"),
        ]
    );
    let project = Scope::Project(model::ProjectId(1));
    assert_eq!(listed(project, cx), switches);
}

#[gpui::test]
fn only_a_project_can_trust_its_pull_requests(cx: &mut TestAppContext) {
    started(FakeLanguageServers, "", cx);
    let [trusting, other] = [1, 2].map(|id| Scope::Project(model::ProjectId(id)));
    let trusts = |scope, cx: &TestAppContext| {
        cx.read(|cx| {
            let pages = &cx.global::<Plugins>().pages;
            pages.server_choices(scope, cx).trusts_pull_requests
        })
    };
    let off = "sandbox_pull_requests = false\n";
    cx.update(|cx| {
        assert_eq!(Settings::load(off, cx).len(), 1, "it's only a project's");
    });
    assert!(!trusts(trusting, cx) && !trusts(other, cx));

    let problems = cx.update(|cx| Settings::load_project(model::ProjectId(1), off, cx));
    assert_eq!(problems, Vec::<String>::new());
    assert!(trusts(trusting, cx) && !trusts(other, cx));
}

#[gpui::test]
fn turning_a_kind_of_folder_off_tells_the_backend_once(cx: &mut TestAppContext) {
    let backend = started(SamplePlugins::default(), "", cx);
    cx.update(|cx| {
        let off = "[plugins.soopy-java.folders]\nmaven-repository = false\n";
        Settings::load(off, cx);
        // Loading the same again tells it nothing new.
        Settings::load(off, cx);
    });
    let off = FoldersOff::from([(SamplePlugins::ID.to_owned(), "maven-repository".to_owned())]);
    assert_eq!(*backend.told.lock().unwrap(), [FoldersOff::new(), off]);
}

#[gpui::test]
fn trusting_a_plugin_tells_the_backend_which_build_is_trusted(cx: &mut TestAppContext) {
    let backend = started(SamplePlugins::default(), "", cx);
    let fingerprint = SamplePlugins::FINGERPRINT;
    let trusted = format!("[plugins.soopy-java.trusted]\n{fingerprint} = true\n");
    cx.update(|cx| {
        Settings::load(&trusted, cx);
        // Loading the same again tells it nothing new.
        Settings::load(&trusted, cx);
    });
    // Trusting another build of it trusts nothing installed.
    cx.update(|cx| Settings::load("[plugins.soopy-java.trusted]\nfeedface = true\n", cx));
    let trusted = Trusted::from([(SamplePlugins::ID.to_owned(), fingerprint.to_owned())]);
    assert_eq!(
        *backend.told_trusted.lock().unwrap(),
        [Trusted::new(), trusted, Trusted::new()]
    );
    // Trusting changed nothing about the folders.
    assert_eq!(*backend.told.lock().unwrap(), [FoldersOff::new()]);
}

#[gpui::test]
fn a_repository_cant_trust_a_plugin(cx: &mut TestAppContext) {
    let backend = started(SamplePlugins::default(), "", cx);
    let refused = cx.update(|cx| {
        let source = format!(
            "plugins.soopy-java.trusted.{} = true\n",
            SamplePlugins::FINGERPRINT
        );
        Settings::load_project(model::ProjectId(1), &source, cx)
    });
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(*backend.told_trusted.lock().unwrap(), [Trusted::new()]);
}

#[gpui::test]
fn nothing_is_lent_or_looked_for_before_the_settings_are_read(cx: &mut TestAppContext) {
    let backend = Arc::new(SamplePlugins::default());
    cx.update(|cx| declare_settings(backend.clone(), cx));
    cx.run_until_parked();
    assert!(backend.told.lock().unwrap().is_empty());
    assert!(backend.told_trusted.lock().unwrap().is_empty());
    assert!(backend.refreshed.lock().unwrap().is_empty());
}

#[gpui::test]
fn a_plugin_installed_while_tarkka_runs_has_its_settings_from_the_file(cx: &mut TestAppContext) {
    let backend = SamplePlugins::default();
    let installed = std::mem::take(&mut *backend.installed.lock().unwrap());
    // Its settings aren't a mistake while it isn't there.
    let backend = started(backend, "plugins.soopy-java.enabled = false\n", cx);
    assert_eq!(listed(Scope::Everywhere, cx), []);
    let install = |plugins: Vec<PluginSummary>, cx: &mut TestAppContext| {
        *backend.installed.lock().unwrap() = plugins;
        backend.changed.lock().unwrap().as_ref().unwrap()();
        cx.run_until_parked();
    };
    install(installed, cx);
    assert_eq!(choices(cx).off, BTreeSet::from([SamplePlugins::ID.into()]));
    // The rest of its page is only there while it's on.
    assert_eq!(listed(Scope::Everywhere, cx).len(), 3);
    install(Vec::new(), cx);
    assert_eq!(listed(Scope::Everywhere, cx), []);
}

#[gpui::test]
fn choosing_ones_own_copy_finds_the_plugins_again(cx: &mut TestAppContext) {
    let backend = started(SamplePlugins::default(), "", cx);
    cx.update(|cx| Settings::load("plugins.markdown-lint.use_own_copy = true\n", cx));
    cx.run_until_parked();
    let local = PluginChoices {
        local: BTreeSet::from(["markdown-lint".into()]),
        ..PluginChoices::default()
    };
    let refreshed = || backend.refreshed.lock().unwrap().last().cloned();
    assert_eq!(refreshed(), Some(local));
    // A repository's own settings can't.
    cx.update(|cx| Settings::load("", cx));
    let refused = cx.update(|cx| {
        let source = "plugins.markdown-lint.use_own_copy = true\n";
        Settings::load_project(model::ProjectId(1), source, cx)
    });
    cx.run_until_parked();
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refreshed(), Some(PluginChoices::default()));
}

#[gpui::test]
fn a_plugin_only_a_project_turns_on_is_wanted(cx: &mut TestAppContext) {
    started(
        SamplePlugins::default(),
        "plugins.markdown-lint.enabled = false\n",
        cx,
    );
    let off = |cx: &mut TestAppContext| cx.read(|cx| cx.global::<Plugins>().found_with.off.len());
    assert_eq!(off(cx), 1);
    cx.update(|cx| {
        let source = "plugins.markdown-lint.enabled = true\n";
        Settings::load_project(model::ProjectId(1), source, cx)
    });
    cx.run_until_parked();
    assert_eq!(off(cx), 0);
}

#[gpui::test]
fn a_failed_download_is_tried_again_and_said_once(cx: &mut TestAppContext) {
    let backend = SamplePlugins {
        failing: std::sync::Mutex::new(3),
        ..SamplePlugins::default()
    };
    let backend = started(backend, "", cx);
    let downloads = || *backend.downloads.lock().unwrap();
    let before = downloads();
    for _ in 0..10 {
        cx.executor().advance_clock(LONGEST_RETRY);
        cx.run_until_parked();
    }
    assert!(before <= 2, "{before}");
    // The three that failed, and the one that worked.
    assert_eq!(downloads(), 4);
    cx.read(|cx| assert_eq!(cx.global::<Plugins>().said_downloading, []));
}

#[gpui::test]
fn a_projects_options_are_its_own_and_reach_its_servers(cx: &mut TestAppContext) {
    started(SamplePlugins::with_options(), "", cx);
    let chosen = |scope, cx: &mut TestAppContext| {
        cx.read(|cx| {
            let choices = cx.global::<Plugins>().pages.server_choices(scope, cx);
            choices.options[SamplePlugins::ID].clone()
        })
    };
    let text = |value: &str| OptionValue::Text(value.into());
    let list = |of: &[&str]| OptionValue::List(of.iter().map(|&it| it.to_owned()).collect());
    let expected = |jdk, excluded: &[&str], classpath: &[&str]| {
        model::ServerOptions::from([
            ("jdk".to_owned(), text(jdk)),
            ("excluded".to_owned(), list(excluded)),
            ("classpath".to_owned(), list(classpath)),
        ])
    };
    let project = Scope::Project(model::ProjectId(1));
    assert_eq!(chosen(project, cx), expected("", &[], &[]));
    let source = "[plugins.soopy-java.servers.soopy-java]\nexcluded = ['generated']\n";
    cx.update(|cx| assert_eq!(Settings::load(source, cx), Vec::<String>::new()));
    let own = "[plugins.soopy-java.servers.soopy-java]\n\
               jdk = '/opt/jdk-26'\nexcluded = []\nclasspath = ['libs/a.jar']\n";
    let problems = cx.update(|cx| Settings::load_project(model::ProjectId(1), own, cx));
    // Even a JDK that isn't on this machine now.
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(
        chosen(project, cx),
        expected("/opt/jdk-26", &[], &["libs/a.jar"])
    );
    assert_eq!(
        chosen(Scope::Everywhere, cx),
        expected("", &["generated"], &[])
    );
}

#[gpui::test]
fn languages_with_two_servers_on_have_a_choice(cx: &mut TestAppContext) {
    started(FakeLanguageServers, "", cx);
    let [jdtls, java_next] = FAKE_JAVA_SERVERS;
    let choice = ("Languages", "languages.java.server");
    let options = (
        "java-next",
        "plugins.sample-java-next.servers.sample-java-next.indexing",
    );
    assert!(listed(Scope::Everywhere, cx).contains(&choice));
    assert!(listed(Scope::Everywhere, cx).contains(&options));
    cx.update(|cx| {
        let source = format!(
            "languages.java.server = '{java_next}'\n[plugins.{java_next}.servers.{java_next}]\nindexing = 'full'\n"
        );
        assert_eq!(Settings::load(&source, cx), Vec::<String>::new());
    });
    let chosen = choices(cx);
    assert_eq!(chosen.servers["java"].as_deref(), Some(java_next));
    assert_eq!(
        chosen.options[java_next]["indexing"],
        model::OptionValue::Text("full".into())
    );

    cx.update(|cx| Settings::load(&format!("plugins.{jdtls}.enabled = false\n"), cx));
    assert!(!listed(Scope::Everywhere, cx).contains(&choice));
    assert_eq!(choices(cx).off, BTreeSet::from([jdtls.to_owned()]));
}

#[gpui::test]
fn a_server_turned_off_in_an_earlier_version_stays_off(cx: &mut TestAppContext) {
    /// Has a server with the ID the real one has.
    #[derive(Debug)]
    struct RustAnalyzer;
    impl LanguageServerBackend for RustAnalyzer {
        fn providers(&self) -> Vec<ServerProvider> {
            let mut rust = FakeLanguageServers.providers().remove(0);
            rust.id = "rust-analyzer".into();
            vec![rust]
        }

        fn start(
            &self,
            _: model::Workspace<'_>,
            _: &str,
            _: &model::ServerOptions,
            _: model::ProgressSender,
        ) -> model::Starting {
            unreachable!("nothing opens a file")
        }
    }
    started(RustAnalyzer, "languages.rust.language_server = false\n", cx);
    assert_eq!(choices(cx).off, BTreeSet::from(["rust-analyzer".into()]));
}
