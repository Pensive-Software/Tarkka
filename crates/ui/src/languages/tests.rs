use gpui::TestAppContext;
use model::{
    LanguageServerBackend,
    fixtures::{FAKE_JAVA_SERVERS, FakeLanguageServers},
};
use settings::Settings;

use super::*;

fn declared(cx: &mut TestAppContext) {
    cx.update(|cx| declare_settings(&FakeLanguageServers.providers(), cx));
}

/// The keys listed for `scope`, in order, on the page called `page`.
fn listed(page: &str, scope: Scope, cx: &App) -> Vec<&'static str> {
    let outline = crate::settings::outline_for_tests(scope, None, cx);
    let languages = outline
        .iter()
        .find(|category| category.name == CATEGORY.name())
        .expect("Languages is listed");
    let page = languages
        .pages
        .iter()
        .find(|known| known.name == page)
        .expect("the page is listed");
    page.settings.iter().map(|setting| setting.key()).collect()
}

#[gpui::test]
fn a_group_with_one_server_only_turns_it_on_and_off(cx: &mut TestAppContext) {
    declared(cx);
    cx.update(|cx| {
        assert_eq!(
            listed("Rust", Scope::Everywhere, cx),
            ["languages.rust.language_server"]
        );
        assert_eq!(choices_in(Scope::Everywhere, cx).servers.get("rust"), None);
        Settings::load("languages.rust.language_server = false\n", cx);
        assert_eq!(
            choices_in(Scope::Everywhere, cx).servers.get("rust"),
            Some(&None)
        );
    });
}

#[gpui::test]
fn a_servers_options_show_while_its_chosen_and_on(cx: &mut TestAppContext) {
    declared(cx);
    let [jdtls, java_next] = FAKE_JAVA_SERVERS;
    let indexing = format!("language_servers.{java_next}.indexing");
    cx.update(|cx| {
        assert_eq!(
            listed("Java", Scope::Everywhere, cx),
            ["languages.java.language_server", "languages.java.server"]
        );
        let source = format!(
            "[languages.java]\nserver = '{java_next}'\n\n[language_servers.{java_next}]\nindexing = 'full'\n"
        );
        assert_eq!(Settings::load(&source, cx), Vec::<String>::new());
        assert_eq!(
            listed("Java", Scope::Everywhere, cx),
            [
                "languages.java.language_server",
                "languages.java.server",
                indexing.as_str()
            ]
        );
        let choices = choices_in(Scope::Everywhere, cx);
        assert_eq!(
            choices.servers.get("java"),
            Some(&Some(java_next.to_owned()))
        );
        assert_eq!(choices.options[java_next]["indexing"], "full");

        let off = format!("[languages.java]\nserver = '{java_next}'\nlanguage_server = false\n");
        assert_eq!(Settings::load(&off, cx), Vec::<String>::new());
        assert_eq!(
            listed("Java", Scope::Everywhere, cx),
            ["languages.java.language_server"]
        );
        assert_eq!(
            choices_in(Scope::Everywhere, cx).servers.get("java"),
            Some(&None)
        );

        let unknown = Settings::load(&format!("languages.java.server = '{jdtls}x'\n"), cx);
        assert_eq!(unknown.len(), 1, "{unknown:?}");
    });
}

#[gpui::test]
fn declaring_again_keeps_the_settings_made(cx: &mut TestAppContext) {
    declared(cx);
    declared(cx);
    let problems = cx.update(|cx| Settings::load("languages.rust.language_server = false\n", cx));
    assert_eq!(problems, Vec::<String>::new());
}
