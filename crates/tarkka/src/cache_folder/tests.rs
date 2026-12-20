use gpui::TestAppContext;
use settings::bad_value;

use super::*;

#[gpui::test]
fn servers_install_in_the_cache_folder_and_a_relative_one_is_ignored(cx: &mut TestAppContext) {
    let servers = Arc::new(lsp::LanguageServers::default());
    let by_default = default().as_deref().map(language_servers);
    cx.update(|cx| init(servers.clone(), cx));
    assert_eq!(servers.folder(), by_default);

    let chosen = std::env::temp_dir().join("tarkka-cache");
    let source = format!("[cache]\nfolder = '{}'\n", chosen.display());
    let problems = cx.update(|cx| Settings::load(&source, cx));
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(servers.folder(), Some(chosen.join("language-servers")));

    let problems = cx.update(|cx| Settings::load("cache.folder = 'tarkka-cache'\n", cx));
    assert_eq!(
        problems,
        [bad_value("cache.folder", "it must be an absolute path")]
    );
    assert_eq!(servers.folder(), by_default);
}
