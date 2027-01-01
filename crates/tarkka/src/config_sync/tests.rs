use gpui::TestAppContext;
use model::{
    TomlFile,
    fixtures::{FakeConfig, TARKKA},
};
use theme::ActiveTheme;

use super::*;

fn synced(config: &Arc<FakeConfig>, cx: &mut TestAppContext) -> Entity<Projects> {
    let projects = cx.new(|cx| model::fixtures::projects(cx));
    cx.update(|cx| {
        theme::init(cx);
        ui::init(cx);
        init(config.clone(), projects.clone(), cx);
    });
    cx.run_until_parked();
    projects
}

#[gpui::test]
fn a_project_file_applies_in_its_project_and_records_the_repository(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("", &[]));
    let text = "theme = \"tarkka-paper\"\n\n[project]\npath = \"~/Projects/tarkka\"\n";
    config.edit_project("mine", text);
    let projects = synced(&config, cx);
    cx.update(|cx| {
        assert_eq!(
            theme::THEME.get_in(Scope::Project(TARKKA), cx),
            "tarkka-paper"
        );
        assert_eq!(theme::THEME.get_in(Scope::Everywhere, cx), "tarkka-dark");
    });
    let id = projects.read_with(cx, |projects, _| {
        let project = projects.project(TARKKA).unwrap();
        project.repository.identity.id.clone().unwrap()
    });
    let saved = config.read_projects().unwrap();
    let saved = &saved.iter().find(|file| file.name == "mine").unwrap().text;
    assert!(saved.contains(&format!("id = \"{id}\"")), "{saved}");
    assert!(saved.contains("first_commit = "), "{saved}");
}

#[gpui::test]
fn picking_a_theme_a_project_shares_sets_it_only_in_that_project(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("", &[]));
    let projects = synced(&config, cx);
    projects.update(cx, |projects, cx| projects.read_themes(TARKKA, cx).detach());
    cx.run_until_parked();
    cx.update(|cx| {
        let project = Scope::Project(TARKKA);
        theme::install(project, cx);
        let theme = cx.global::<Settings>().find("theme").unwrap();
        let settings::ControlState::Select { options, .. } = theme.state(project, cx) else {
            panic!("the theme is a select");
        };
        let dusk = options
            .iter()
            .position(|option| *option == "team-dusk")
            .unwrap();
        let target = EditTarget {
            shown: project,
            edited: Scope::Everywhere,
        };
        theme.choose(dusk, target, cx);
    });
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(cx.theme().name, "project/team-dusk"));
    assert_eq!(config.settings(), "");
    let saved = config.read_projects().unwrap();
    assert!(
        saved[0].text.contains("theme = \"project/team-dusk\""),
        "{saved:?}"
    );
}

#[gpui::test]
fn the_first_edit_in_a_project_starts_its_file(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("", &[]));
    synced(&config, cx);
    cx.update(|cx| {
        let density = cx.global::<Settings>().find("density").unwrap();
        let project = Scope::Project(TARKKA);
        density.step(1, project.into(), cx);
    });
    cx.run_until_parked();
    let saved = config.read_projects().unwrap();
    assert_eq!(saved.len(), 1, "{saved:?}");
    let TomlFile { name, text } = &saved[0];
    assert_eq!(name, "tarkka");
    assert!(
        text.contains("[project]") && text.contains("density = "),
        "{text}"
    );
    assert_eq!(config.settings(), "");
}

#[gpui::test]
fn a_setting_changed_in_the_app_is_saved_to_the_file(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("# my settings\n", &[]));
    synced(&config, cx);
    cx.update(|cx| {
        let density = cx.global::<Settings>().find("density").unwrap();
        density.step(1, Scope::Everywhere.into(), cx);
    });
    cx.run_until_parked();
    let saved = config.settings();
    assert!(saved.contains("# my settings\n"), "{saved}");
    assert!(saved.contains("density = "), "{saved}");
}

#[gpui::test]
fn duplicating_the_theme_saves_a_copy_and_uses_it(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("", &[]));
    synced(&config, cx);
    cx.update(|cx| {
        let theme = cx.global::<Settings>().find("theme").unwrap();
        theme.run_action(0, Scope::Everywhere.into(), cx);
    });
    cx.run_until_parked();
    let themes = config.read_themes().unwrap();
    assert_eq!(themes.len(), 1);
    assert_eq!(themes[0].name, "tarkka-dark-copy");
    assert!(config.settings().contains("theme = \"tarkka-dark-copy\""));
    cx.update(|cx| assert_eq!(cx.theme().name, "tarkka-dark-copy"));
}

#[gpui::test]
fn duplicating_everywheres_theme_leaves_the_projects_alone(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("", &[]));
    synced(&config, cx);
    cx.update(|cx| {
        let project = Scope::Project(TARKKA);
        let theme = cx.global::<Settings>().find("theme").unwrap();
        Settings::load_project(TARKKA, "theme = \"tarkka-paper\"\n", cx);
        theme::install(project, cx);
        theme.run_action(0, Scope::Everywhere.into(), cx);
    });
    cx.run_until_parked();
    let TomlFile { name, text } = config.read_themes().unwrap().remove(0);
    assert_eq!(name, "tarkka-dark-copy");
    assert!(text.contains("# A copy of Tarkka Dark."), "{text}");
    assert!(config.settings().contains("theme = \"tarkka-dark-copy\""));
    cx.update(|cx| {
        let theme = theme::THEME.get_in(Scope::Project(TARKKA), cx);
        assert_eq!(theme, "tarkka-paper");
    });
}

#[gpui::test]
fn duplicating_a_projects_theme_uses_the_copy_in_the_project(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("", &[]));
    synced(&config, cx);
    cx.update(|cx| {
        let project = Scope::Project(TARKKA);
        let theme = cx.global::<Settings>().find("theme").unwrap();
        Settings::load_project(TARKKA, "theme = \"tarkka-paper\"\n", cx);
        theme.run_action(0, project.into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(config.settings(), "");
    cx.update(|cx| {
        assert_eq!(
            theme::THEME.get_in(Scope::Project(TARKKA), cx),
            "tarkka-paper-copy"
        );
    });
}

#[gpui::test]
fn duplicating_a_shared_theme_keeps_the_copy_in_its_project(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("", &[]));
    let projects = synced(&config, cx);
    let read = |cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| projects.read_themes(TARKKA, cx).detach());
        cx.run_until_parked();
    };
    read(cx);
    for _ in 0..2 {
        cx.update(|cx| {
            let theme = cx.global::<Settings>().find("theme").unwrap();
            Settings::load_project(TARKKA, "theme = \"project/team-dusk\"\n", cx);
            let target = EditTarget {
                shown: Scope::Project(TARKKA),
                edited: Scope::Everywhere,
            };
            theme.run_action(0, target, cx);
        });
        cx.run_until_parked();
    }
    let themes = projects.read_with(cx, |projects, _| projects.themes(TARKKA).unwrap().to_vec());
    let names: Vec<_> = themes.iter().map(|theme| theme.name.as_str()).collect();
    assert_eq!(names, ["team-dusk", "team-dusk-copy", "team-dusk-copy-2"]);
    let copy = &themes[1].text;
    assert!(copy.contains("extends = \"project/team-dusk\""), "{copy}");
    assert_eq!(config.read_themes().unwrap(), []);
    assert_eq!(config.settings(), "");
    cx.update(|cx| {
        assert_eq!(
            theme::THEME.get_in(Scope::Project(TARKKA), cx),
            "project/team-dusk-copy-2"
        );
        assert_eq!(theme::apply(cx), Vec::<String>::new());
    });
}

#[gpui::test]
fn a_shared_theme_is_reported_missing_only_once_its_projects_are_read(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("theme = \"tarkka-light\"\n", &[]));
    let projects = synced(&config, cx);
    cx.update(|cx| {
        Settings::load_project(TARKKA, "theme = \"project/gone\"\n", cx);
        theme::install(Scope::Project(TARKKA), cx);
        assert_eq!(theme::apply(cx), Vec::<String>::new());
        assert_eq!(cx.theme().name, "Tarkka Light");
    });
    projects.update(cx, |projects, cx| projects.read_themes(TARKKA, cx).detach());
    cx.run_until_parked();
    let problems = cx.update(theme::apply);
    assert_eq!(problems, ["There's no theme named `project/gone`"]);
}

#[gpui::test]
fn a_setting_the_file_gets_wrong_is_ignored_with_a_warning(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("density = 3\n", &[]));
    synced(&config, cx);
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| {
        let held = notices.held();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].notice.severity, Severity::Warning);
    });
    assert_eq!(config.settings(), "density = 3\n");
}

#[gpui::test]
fn a_theme_problem_is_warned_about_once_and_only_until_its_gone(cx: &mut TestAppContext) {
    let config = Arc::new(FakeConfig::new("theme = \"gone\"\n", &[]));
    synced(&config, cx);
    let counts = |cx: &mut TestAppContext| {
        let notices = cx.update(Notices::global);
        notices.read_with(cx, |notices, _| {
            let held = notices.held().into_iter();
            held.map(|held| held.count).collect::<Vec<_>>()
        })
    };
    cx.update(|cx| {
        let density = cx.global::<Settings>().find("density").unwrap();
        density.step(1, Scope::Everywhere.into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(counts(cx), [1]);
    cx.update(|cx| theme::THEME.set("tarkka-light".into(), cx));
    cx.run_until_parked();
    assert_eq!(counts(cx), Vec::<usize>::new());
}
