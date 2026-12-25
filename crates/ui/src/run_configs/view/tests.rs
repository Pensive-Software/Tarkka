use std::{path::Path, sync::Arc};

use gpui::{TestAppContext, VisualTestContext};
use model::{
    GitBackend as _, Version,
    fixtures::{self, FakeGit, TARKKA, TARKKA_ROOT},
};

use super::*;
use crate::settings::Place;

fn config(name: &str, command: &str, kind: RunKind) -> RunConfig {
    RunConfig {
        name: name.into(),
        command: command.into(),
        kind,
    }
}

fn why(checked: Result<RunConfig, Refusal>) -> String {
    checked.unwrap_err().why.to_string()
}

#[test]
fn a_configuration_needs_a_name_and_a_command() {
    let check = |name, command| check(name, command, RunKind::Local, None, &[]);
    assert_eq!(why(check(" ", "cargo run")), "Give it a name");
    assert_eq!(why(check("trace", "")), "Give it a command to run");
    let trimmed = check(" trace ", " cargo run ").unwrap();
    assert_eq!(
        (trimmed.name.as_str(), trimmed.command.as_str()),
        ("trace", "cargo run")
    );
}

#[test]
fn a_name_is_refused_where_another_configuration_has_it() {
    let all = [
        config("tarkka", "cargo run", RunKind::Project),
        config("trace", "cargo run", RunKind::Local),
        config("docs", "mdbook serve", RunKind::Local),
    ];
    let adding = |name, kind| why(check(name, "x", kind, None, &all));
    assert_eq!(
        adding("docs", RunKind::Local),
        "There's already one called docs"
    );
    assert_eq!(
        adding("tarkka", RunKind::Local),
        "The project has one called tarkka"
    );
    assert_eq!(
        adding("trace", RunKind::Project),
        "You have a local one called trace"
    );

    let editing = |name, kind, edits| check(name, "x", kind, Some(edits), &all);
    let docs = (RunKind::Local, "docs");
    assert!(editing("docs", RunKind::Local, docs).is_ok());
    assert!(editing("trace", RunKind::Local, docs).is_err());
    assert!(
        editing("docs", RunKind::Project, docs).is_ok(),
        "moving it alone"
    );
    let tarkka = (RunKind::Project, "tarkka");
    assert!(editing("tarkka", RunKind::Local, tarkka).is_ok());
    assert_eq!(
        why(editing("trace", RunKind::Local, tarkka)),
        "You have a local one called trace"
    );
}

/// A window on tarkka's local configurations, `local` being the user's settings for it.
fn local_window<'a>(
    local: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<RunConfigsView>, &'a mut VisualTestContext) {
    crate::test_support::init(cx);
    cx.update(|cx| Settings::load_project(TARKKA.0, local, cx));
    let projects = cx.new(|cx| fixtures::projects(cx));
    cx.add_window_view(|_, cx| RunConfigsView::new(projects, TARKKA, RunKind::Local, cx))
}

/// Settings open on Run, `local` being the user's settings for tarkka, and the tables of
/// both kinds.
fn run_page<'a>(
    local: &str,
    cx: &'a mut TestAppContext,
) -> ([Entity<RunConfigsView>; 2], &'a mut VisualTestContext) {
    crate::test_support::init(cx);
    let projects = cx.new(|cx| fixtures::projects(cx));
    run_page_of(projects, local, cx)
}

/// [`run_page`] on the sample projects as `git` reads them.
fn run_page_on<'a>(
    git: Arc<FakeGit>,
    local: &str,
    cx: &'a mut TestAppContext,
) -> ([Entity<RunConfigsView>; 2], &'a mut VisualTestContext) {
    crate::test_support::init(cx);
    let projects = cx.new(|_| fixtures::trusting(git));
    projects
        .update(cx, |projects, cx| projects.read_run_configs(TARKKA, cx))
        .detach();
    run_page_of(projects, local, cx)
}

fn run_page_of<'a>(
    projects: Entity<Projects>,
    local: &str,
    cx: &'a mut TestAppContext,
) -> ([Entity<RunConfigsView>; 2], &'a mut VisualTestContext) {
    cx.update(|cx| Settings::load_project(TARKKA.0, local, cx));
    let (settings, cx) = crate::test_support::settings_window(projects, cx);
    settings.update(cx, |view, cx| {
        view.jump_to_place(Place::Category(&super::super::CATEGORY), cx)
    });
    cx.run_until_parked();
    let tables = settings.read_with(cx, |settings, _| {
        RunKind::ALL.map(|kind| settings.run_configs_view(kind).unwrap())
    });
    (tables, cx)
}

fn names(view: &Entity<RunConfigsView>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |view, cx| {
        view.configs(cx)
            .into_iter()
            .map(|config| config.name)
            .collect()
    })
}

fn move_to(view: &Entity<RunConfigsView>, row: usize, kind: RunKind, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| {
        view.open(row, window, cx);
        view.save_as(kind, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

#[gpui::test]
fn for_only_you_moves_a_project_configuration_to_yours_and_slides_it_there(
    cx: &mut TestAppContext,
) {
    let ([project, local], cx) = run_page(TRACE, cx);
    move_to(&project, 1, RunKind::Local, cx);
    assert_eq!(names(&project, cx), ["tarkka", "mocks"]);
    assert_eq!(names(&local, cx), ["trace", "demo"]);

    let arriving = |cx: &mut VisualTestContext| {
        local.read_with(cx, |local, _| {
            local.arriving.as_ref().map(|it| it.name.clone())
        })
    };
    assert_eq!(arriving(cx).as_deref(), Some("demo"));
    crate::test_support::run_frames(cx, RunTable::SLIDE / 2);
    let (from, to) = local.read_with(cx, |local, _| {
        let arriving = local.arriving.as_ref().unwrap();
        (
            arriving.from,
            arriving.landing.get().expect("its row is laid out"),
        )
    });
    assert!(
        from.origin.y < to.origin.y,
        "{from:?} slides down to {to:?}"
    );
    assert_eq!(from.size.width, to.size.width);
    crate::test_support::run_frames(cx, RunTable::SLIDE * 2);
    assert_eq!(arriving(cx), None, "it's landed");
}

#[gpui::test]
fn for_everyone_moves_your_configuration_into_the_project_file(cx: &mut TestAppContext) {
    let ([project, local], cx) = run_page(TRACE, cx);
    move_to(&local, 0, RunKind::Project, cx);
    assert_eq!(names(&project, cx), ["tarkka", "demo", "mocks", "trace"]);
    assert_eq!(names(&local, cx), Vec::<String>::new());
    let written = project.read_with(cx, |view, cx| {
        let projects = view.projects.read(cx);
        projects
            .run_configs(TARKKA)
            .last()
            .map(|it| it.command.clone())
    });
    assert_eq!(written.as_deref(), Some("RUST_LOG=debug cargo run"));
}

#[gpui::test]
fn a_renamed_project_configuration_keeps_its_table_in_the_file(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let (root, file) = (Path::new(TARKKA_ROOT), Path::new(PROJECT_FILE));
    let text = "[[run]]\n# The app\nname = \"tarkka\"\ncommand = \"cargo run\"\nfolder = \"app\"\n";
    git.write_file(root, file, text.as_bytes()).unwrap();
    let ([project, _], cx) = run_page_on(git.clone(), "", cx);
    assert_eq!(names(&project, cx), ["tarkka"]);

    typed(&project, 0, ("app", "cargo run"), cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(names(&project, cx), ["app"]);
    let Version::Text(written) = git.read_file(root, file).unwrap() else {
        panic!("{PROJECT_FILE} isn't text");
    };
    for kept in ["# The app", "folder = \"app\""] {
        assert!(written.contains(kept), "{kept} is gone from:\n{written}");
    }
}

#[gpui::test]
fn a_move_the_project_file_refuses_leaves_yours_as_they_were(cx: &mut TestAppContext) {
    let ([project, local], cx) = run_page(TRACE, cx);
    let projects = project.read_with(cx, |view, _| view.projects.clone());
    let untrust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, false, cx));
    cx.run_until_parked();
    drop(untrust);
    move_to(&local, 0, RunKind::Project, cx);
    assert_eq!(names(&local, cx), ["trace"]);
    assert_eq!(names(&project, cx), ["tarkka", "demo", "mocks"]);
    let refused = local.read_with(cx, |local, _| {
        local
            .open
            .as_ref()?
            .refused
            .as_ref()
            .map(|it| it.why.clone())
    });
    assert_eq!(
        refused.as_deref(),
        Some("Couldn't save .tarkka/project.toml")
    );
}

#[gpui::test]
fn an_untrusted_projects_configurations_cant_be_changed_until_its_trusted(cx: &mut TestAppContext) {
    let ([project, _], cx) = run_page("", cx);
    let projects = project.read_with(cx, |view, _| view.projects.clone());
    let can_change = |cx: &mut VisualTestContext| {
        project.read_with(cx, |view, cx| view.can_change(RunKind::Project, cx))
    };
    assert!(can_change(cx));
    let untrust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, false, cx));
    cx.run_until_parked();
    drop(untrust);
    assert!(!can_change(cx));
    assert!(
        cx.debug_bounds("trust-project").is_some(),
        "the row offers trust"
    );
    let trust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, true, cx));
    cx.run_until_parked();
    drop(trust);
    assert!(can_change(cx));
}

fn local(view: &Entity<RunConfigsView>, cx: &mut VisualTestContext) -> Vec<(String, String)> {
    view.read_with(cx, |view, cx| {
        view.configs(cx)
            .into_iter()
            .map(|config| (config.name, config.command))
            .collect()
    })
}

fn typed(
    view: &Entity<RunConfigsView>,
    row: usize,
    text: (&str, &str),
    cx: &mut VisualTestContext,
) {
    view.update_in(cx, |view, window, cx| view.typed(row, text, window, cx));
    cx.run_until_parked();
}

fn pair(name: &str, command: &str) -> (String, String) {
    (name.into(), command.into())
}

const TRACE: &str = "[[run]]\nname = \"trace\"\ncommand = \"RUST_LOG=debug cargo run\"\n";

#[gpui::test]
fn enter_adds_whats_typed_to_your_settings_for_the_project(cx: &mut TestAppContext) {
    let (view, cx) = local_window("", cx);
    typed(&view, 0, ("trace", "RUST_LOG=trace cargo run"), cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(
        local(&view, cx),
        [pair("trace", "RUST_LOG=trace cargo run")]
    );
    assert!(view.read_with(cx, |view, _| view.open.is_none()));
}

#[gpui::test]
fn saving_an_open_row_changes_that_configuration(cx: &mut TestAppContext) {
    let (view, cx) = local_window(TRACE, cx);
    typed(&view, 0, ("trace", "RUST_LOG=trace cargo run"), cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(
        local(&view, cx),
        [pair("trace", "RUST_LOG=trace cargo run")]
    );
}

#[gpui::test]
fn delete_removes_the_open_configuration(cx: &mut TestAppContext) {
    let (view, cx) = local_window(TRACE, cx);
    typed(&view, 0, ("trace", "RUST_LOG=debug cargo run"), cx);
    view.update(cx, |view, cx| view.delete(cx));
    assert_eq!(local(&view, cx), []);
}

#[gpui::test]
fn escape_leaves_the_configurations_as_they_were(cx: &mut TestAppContext) {
    let (view, cx) = local_window(TRACE, cx);
    typed(&view, 0, ("trace", "echo changed"), cx);
    cx.simulate_keystrokes("escape");
    assert_eq!(
        local(&view, cx),
        [pair("trace", "RUST_LOG=debug cargo run")]
    );
    assert!(view.read_with(cx, |view, _| view.open.is_none()));
}

const TRACE_AND_DOCS: &str = "[[run]]\nname = \"trace\"\ncommand = \"RUST_LOG=debug cargo run\"\n\n[[run]]\nname = \"docs\"\ncommand = \"mdbook serve docs\"\n";

fn load(local: &str, cx: &mut VisualTestContext) {
    cx.update(|_, cx| Settings::load_project(TARKKA.0, local, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn an_open_row_saves_its_configuration_after_one_above_it_goes(cx: &mut TestAppContext) {
    let (view, cx) = local_window(TRACE_AND_DOCS, cx);
    typed(&view, 1, ("docs", "mdbook serve"), cx);
    load(&TRACE_AND_DOCS[TRACE.len() + 1..], cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(local(&view, cx), [pair("docs", "mdbook serve")]);
}

#[gpui::test]
fn an_open_row_closes_when_its_configuration_goes(cx: &mut TestAppContext) {
    let (view, cx) = local_window(TRACE_AND_DOCS, cx);
    typed(&view, 0, ("trace", "echo changed"), cx);
    load(&TRACE_AND_DOCS[TRACE.len() + 1..], cx);
    assert!(view.read_with(cx, |view, _| view.open.is_none()));
    cx.simulate_keystrokes("enter");
    view.update(cx, |view, cx| view.delete(cx));
    assert_eq!(local(&view, cx), [pair("docs", "mdbook serve docs")]);
}

#[gpui::test]
fn a_refused_name_keeps_the_row_open_and_saves_nothing(cx: &mut TestAppContext) {
    let (view, cx) = local_window("", cx);
    typed(&view, 0, ("tarkka", "echo mine"), cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(local(&view, cx), []);
    let refused = view.read_with(cx, |view, _| {
        view.open
            .as_ref()?
            .refused
            .as_ref()
            .map(|it| it.why.clone())
    });
    assert_eq!(
        refused.as_deref(),
        Some("The project has one called tarkka")
    );
}
