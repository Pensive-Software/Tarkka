use gpui::{AppContext as _, TestAppContext};
use model::fixtures::{self, TARKKA};

use super::*;

#[gpui::test]
fn the_users_own_configurations_follow_the_projects_as_local(cx: &mut TestAppContext) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    cx.update(|cx| {
        declare_settings(cx);
        let local = "[[run]]\nname = \"tarkka\"\ncommand = \"echo mine\"\n";
        assert!(Settings::load_project(TARKKA, local, cx).is_empty());
        let configs = run_configs(projects.read(cx), TARKKA, cx);
        let last = configs.last().unwrap();
        assert_eq!(
            (last.kind, last.name.as_str(), last.command.as_str()),
            (RunKind::Local, "tarkka", "echo mine")
        );
        assert_eq!(configs[0].kind, RunKind::Project);
        assert_eq!(configs[0].name, "tarkka");
    });
}

#[gpui::test]
fn a_script_is_listed_after_a_configuration_with_its_name(cx: &mut TestAppContext) {
    let package = r#"{ "scripts": { "tarkka": "vite" } }"#;
    let projects = cx.new(|cx| fixtures::packaged_projects(package, cx));
    cx.update(|cx| {
        declare_settings(cx);
        let configs = run_configs(projects.read(cx), TARKKA, cx);
        let named = configs.iter().filter(|config| config.name == "tarkka");
        let kinds: Vec<_> = named.map(|config| config.kind).collect();
        assert_eq!(kinds, [RunKind::Project, RunKind::Script]);
    });
}
