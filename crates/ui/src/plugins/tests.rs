use std::sync::Arc;

use gpui::TestAppContext;
use settings::Settings;

use super::*;

fn declared(cx: &mut TestAppContext) -> Arc<SamplePlugins> {
    let backend = Arc::new(SamplePlugins::default());
    cx.update(|cx| declare_settings(backend.clone(), cx));
    // The folders are found off the main thread.
    cx.run_until_parked();
    backend
}

#[gpui::test]
fn a_plugin_that_reads_folders_gets_a_switch_for_each_kind(cx: &mut TestAppContext) {
    declared(cx);
    cx.update(|cx| {
        let pages: Vec<_> = (cx.global::<Settings>().declared())
            .filter(|(page, _)| page.category == &CATEGORY)
            .map(|(page, setting)| (page.name, setting.key()))
            .collect();
        // The plugin that reads nothing has no page.
        assert_eq!(
            pages,
            [
                ("Soopy Java", "plugins.soopy-java.folders.jdks"),
                ("Soopy Java", "plugins.soopy-java.folders.maven-repository"),
                ("Soopy Java", "plugins.soopy-java.folders.gradle-caches"),
            ]
        );
    });
}

#[gpui::test]
fn turning_a_kind_off_tells_the_backend_once(cx: &mut TestAppContext) {
    let backend = declared(cx);
    cx.update(|cx| {
        let off = "[plugins.soopy-java.folders]\nmaven-repository = false\n";
        Settings::load(off, cx);
        // Loading the same again tells it nothing new.
        Settings::load(off, cx);
    });
    let off = FoldersOff::from([(SamplePlugins::ID.to_owned(), "maven-repository".to_owned())]);
    assert_eq!(*backend.told.lock().unwrap(), [FoldersOff::new(), off]);
}
