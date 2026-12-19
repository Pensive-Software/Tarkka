use gpui::{AppContext as _, TestAppContext};
use model::fixtures::{self, TARKKA};

use super::*;

#[gpui::test]
fn the_users_own_configurations_follow_the_projects_as_local(cx: &mut TestAppContext) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    cx.update(|cx| {
        declare_settings(cx);
        let local = "[[run]]\nname = \"tarkka\"\ncommand = \"echo mine\"\n";
        assert!(Settings::load_project(TARKKA.0, local, cx).is_empty());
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
