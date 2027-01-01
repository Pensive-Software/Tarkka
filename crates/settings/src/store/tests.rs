use gpui::TestAppContext;

use super::*;
use crate::{Category, Choice, Control, Setting};

static PALETTE_CATEGORY: Category = Category::new("Command palette", "Tabs and Active");
static APPEARANCE: Category = Category::new("Appearance", "Size");
const PALETTE: Page = Page::new(&PALETTE_CATEGORY, "Tabs");

static SHOW_TABS: Setting<bool> = Setting {
    key: "palette.show_tabs",
    name: "Tabs",
    description: "",
    default: true,
    control: Control::Toggle,
};

static DAYS: Setting<u32> = Setting {
    key: "palette.active_days",
    name: "Active",
    description: "",
    default: 7,
    control: Control::OpenSelect(&|_, _| vec![Choice::new(7, "7 days")]),
};

static SCRIM: Setting<u32> = Setting {
    key: "palette.scrim",
    name: "Scrim",
    description: "",
    default: 50,
    control: Control::Segmented(&|_, _| vec![Choice::new(0, "None"), Choice::new(50, "50%")]),
};

static OPACITY: Setting<u32> = Setting {
    key: "palette.opacity",
    name: "Opacity",
    description: "",
    default: 100,
    control: Control::Stepper(&|_, _| vec![Choice::new(70, "70%"), Choice::new(100, "100%")]),
};

static DENSITY: Setting<String> = Setting {
    key: "density",
    name: "Density",
    description: "",
    default: String::new(),
    control: Control::OpenSelect(&|_, _| Vec::new()),
};

fn settings(source: &str, cx: &App) -> (Settings, Vec<String>) {
    let mut settings = Settings::default();
    let palette: [&'static dyn AnySetting; 4] = [&SHOW_TABS, &DAYS, &SCRIM, &OPACITY];
    settings.add(PALETTE, Scopes::Both, palette);
    let size: [&'static dyn AnySetting; 1] = [&DENSITY];
    settings.add(Page::new(&APPEARANCE, "Size"), Scopes::Both, size);
    let mut file = File::default();
    let problems = settings.read(&mut file, source, Scope::Everywhere, cx);
    settings.user = file;
    (settings, problems)
}

fn edited(source: &str, edits: &[(&'static str, Option<toml::Value>)], cx: &App) -> String {
    let (mut settings, _) = settings(source, cx);
    for (key, value) in edits {
        settings.edit(Scope::Everywhere, key, value.clone());
    }
    settings.source().to_string()
}

#[gpui::test]
fn unknown_keys_and_bad_values_are_reported_and_the_rest_apply(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let (settings, problems) = settings(
            r#"
            density = "dense"

            [palette]
            show_tab = false
            active_days = "a week"
            "#,
            cx,
        );
        assert_eq!(
            settings
                .value(Scope::Everywhere, "density")
                .unwrap()
                .as_str(),
            Some("dense")
        );
        assert!(
            settings
                .value(Scope::Everywhere, "palette.active_days")
                .is_none()
        );
        assert_eq!(problems.len(), 2);
        assert!(problems[0].starts_with("`palette.show_tab` isn't a setting"));
        assert!(problems[1].starts_with("`palette.active_days` is ignored because"));
    });
}

#[derive(Debug, PartialEq, serde::Deserialize, serde::Serialize)]
struct Entry {
    name: String,
}

#[gpui::test]
fn a_project_keeps_a_declared_table_for_its_reader(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Settings::declare_project_table::<Vec<Entry>>("entry", cx);
        let text = "[[entry]]\nname = \"one\"\n";
        assert!(Settings::load_project(ProjectId(1), text, cx).is_empty());
        let entries = cx.global::<Settings>().project_table(ProjectId(1), "entry");
        assert_eq!(entries, Some(vec![Entry { name: "one".into() }]));

        let written = [Entry { name: "two".into() }];
        assert!(Settings::set_project_table(
            ProjectId(1),
            "entry",
            &written,
            cx
        ));
        let source = cx
            .global::<Settings>()
            .project_source(ProjectId(1))
            .unwrap()
            .to_string();
        assert_eq!(
            Settings::load_project(ProjectId(1), &source, cx),
            Vec::<String>::new()
        );
        let entries = cx.global::<Settings>().project_table(ProjectId(1), "entry");
        assert_eq!(entries, Some(Vec::from(written)));

        let problems = Settings::load_project(ProjectId(1), "[[entry]]\nnumber = 1\n", cx);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let entries = cx
            .global::<Settings>()
            .project_table::<Vec<Entry>>(ProjectId(1), "entry");
        assert_eq!(entries, None);
    });
}

#[gpui::test]
fn values_outside_the_choices_are_reported_like_bad_values(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let (settings, problems) = settings("[palette]\nscrim = 999\nopacity = 0\n", cx);
        assert!(settings.value(Scope::Everywhere, "palette.scrim").is_none());
        assert!(
            settings
                .value(Scope::Everywhere, "palette.opacity")
                .is_none()
        );
        assert_eq!(
            problems,
            [
                bad_value("palette.scrim", "expected one of 0, 50"),
                bad_value("palette.opacity", "expected one of 70, 100"),
            ]
        );
    });
}

#[gpui::test]
fn a_select_accepts_values_it_doesnt_list(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let (settings, problems) = settings("[palette]\nactive_days = 12\n", cx);
        assert!(problems.is_empty(), "{problems:?}");
        let days = settings
            .value(Scope::Everywhere, "palette.active_days")
            .unwrap();
        assert_eq!(days.as_integer(), Some(12));
    });
}

#[gpui::test]
fn a_quoted_key_with_a_dot_isnt_the_setting(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let (settings, problems) = settings("\"palette.show_tabs\" = false\n", cx);
        assert!(
            settings
                .value(Scope::Everywhere, "palette.show_tabs")
                .is_none()
        );
        assert_eq!(problems, ["`palette.show_tabs` isn't a setting"]);
    });
}

static FIRST: Setting<bool> = Setting {
    key: "shared",
    name: "First",
    description: "",
    default: true,
    control: Control::Toggle,
};

static SECOND: Setting<bool> = Setting {
    key: "shared",
    name: "Second",
    description: "",
    default: true,
    control: Control::Toggle,
};

#[gpui::test]
fn the_first_of_two_settings_with_one_key_wins_and_the_clash_is_reported(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let settings: [&'static dyn AnySetting; 3] = [&FIRST, &FIRST, &SECOND];
        Settings::declare(PALETTE, settings, cx);
        Settings::declare(PALETTE, [&SECOND as &dyn AnySetting], cx);
        let store = cx.global::<Settings>();
        assert_eq!(store.find("shared").unwrap().name(), "First");
        assert_eq!(store.declared().count(), 1);
        assert_eq!(
            Settings::load("", cx),
            ["Two settings are declared with the key `shared`"]
        );
    });
}

#[gpui::test]
fn a_per_project_setting_only_applies_in_a_project(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Settings::declare_per_project(PALETTE, [&SHOW_TABS as &dyn AnySetting], cx);
        let problems = Settings::load("[palette]\nshow_tabs = false\n", cx);
        assert_eq!(
            problems,
            ["`palette.show_tabs` can only be set for a project"]
        );
        assert!(SHOW_TABS.get_in(Scope::Everywhere, cx));
        Settings::load_project(ProjectId(1), "[palette]\nshow_tabs = false\n", cx);
        assert!(!SHOW_TABS.get_in(Scope::Project(ProjectId(1)), cx));
        let store = cx.global::<Settings>();
        assert!(!store.applies(&SHOW_TABS, Scope::Everywhere));
        assert!(store.applies(&SHOW_TABS, Scope::Project(ProjectId(1))));
        let key = SHOW_TABS.key;
        assert_eq!(
            store.owner(Scope::Project(ProjectId(2)), key),
            Scope::Project(ProjectId(2))
        );
    });
}

#[gpui::test]
fn a_per_project_setting_that_clashes_leaves_the_first_alone(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Settings::declare(PALETTE, [&FIRST as &dyn AnySetting], cx);
        Settings::declare_per_project(PALETTE, [&SECOND as &dyn AnySetting], cx);
        assert!(cx.global::<Settings>().applies(&FIRST, Scope::Everywhere));
    });
}

#[gpui::test]
fn invalid_toml_keeps_the_last_good_values(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let (mut settings, _) = settings("density = \"dense\"", cx);
        let mut file = std::mem::take(&mut settings.user);
        let problems = settings.read(&mut file, "density = ", Scope::Everywhere, cx);
        settings.user = file;
        assert_eq!(problems.len(), 1);
        assert_eq!(
            settings
                .value(Scope::Everywhere, "density")
                .unwrap()
                .as_str(),
            Some("dense")
        );
    });
}

#[gpui::test]
fn edits_keep_comments_and_add_tables(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let (mut settings, _) = settings("# Mine\ndensity = \"dense\" # for the laptop\n", cx);
        settings.edit(Scope::Everywhere, "density", Some("calm".into()));
        settings.edit(Scope::Everywhere, "palette.show_tabs", Some(false.into()));
        assert_eq!(
            settings.source(),
            "# Mine\ndensity = \"calm\" # for the laptop\n\n[palette]\nshow_tabs = false\n"
        );
        settings.edit(Scope::Everywhere, "palette.show_tabs", None);
        assert!(
            settings
                .value(Scope::Everywhere, "palette.show_tabs")
                .is_none()
        );
        assert_eq!(
            settings.source(),
            "# Mine\ndensity = \"calm\" # for the laptop\n"
        );
    });
}

#[gpui::test]
fn removing_a_tables_last_key_removes_the_table(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let remove = [("palette.show_tabs", None)];
        for source in [
            "[palette]\nshow_tabs = false\n",
            "palette = { show_tabs = false }\n",
            "palette.show_tabs = false\n",
        ] {
            assert_eq!(edited(source, &remove, cx), "", "{source}");
        }
        assert_eq!(
            edited("[palette]\nshow_tabs = false\nscrim = 0\n", &remove, cx),
            "[palette]\nscrim = 0\n"
        );
    });
}

#[gpui::test]
fn a_table_with_a_comment_stays_when_its_last_key_goes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let source = "# The palette\n[palette]\nshow_tabs = false\n";
        assert_eq!(
            edited(source, &[("palette.show_tabs", None)], cx),
            "# The palette\n[palette]\n"
        );
    });
}

#[gpui::test]
fn removing_a_key_that_isnt_there_changes_nothing(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let remove = [("palette.show_tabs", None)];
        assert_eq!(edited("", &remove, cx), "");
        assert_eq!(edited("[palette]\n", &remove, cx), "[palette]\n");
    });
}

#[gpui::test]
fn edits_replace_whatever_the_file_has_in_a_tables_place(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let write = [("palette.show_tabs", Some(false.into()))];
        for source in [
            "palette = 3\n",
            "[[palette]]\nscrim = 0\n",
            "palette = { scrim = 0 }\n",
        ] {
            let text = edited(source, &write, cx);
            let (settings, _) = settings(&text, cx);
            let value = settings.value(Scope::Everywhere, "palette.show_tabs");
            assert_eq!(value.and_then(toml::Value::as_bool), Some(false), "{text}");
        }
    });
}

#[gpui::test]
fn a_table_value_is_written_so_it_reads_back(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let value: toml::Table = "size = 2\nnames = [\"a\"]".parse().unwrap();
        let value = toml::Value::Table(value);
        let text = edited("", &[("density", Some(value.clone()))], cx);
        assert_eq!(text.parse::<toml::Table>().unwrap()["density"], value);
    });
}

#[gpui::test]
fn edits_to_a_broken_file_stay_in_memory(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let (mut settings, _) = settings("density = ", cx);
        settings.edit(Scope::Everywhere, "density", Some("dense".into()));
        assert_eq!(settings.source(), "density = ");
        assert_eq!(
            settings
                .value(Scope::Everywhere, "density")
                .unwrap()
                .as_str(),
            Some("dense")
        );
    });
}

static PLUGINS: Category = Category::new("Plugins", "For tests");
static TABS_SHOWN: Setting<bool> = Setting {
    key: "plugins.tabs",
    name: "Tabs",
    description: "",
    default: true,
    control: Control::Toggle,
};

/// `settings` as the only ones in the Plugins category, which `scopes` can set.
fn replace(scopes: Scopes, settings: Vec<&'static dyn AnySetting>, cx: &mut App) -> Vec<String> {
    let card = (Page::new(&PLUGINS, "Tabs"), scopes, settings);
    Settings::replace(&PLUGINS, [card], cx)
}

#[gpui::test]
fn a_wrong_value_is_reported_once_its_setting_is_declared(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Settings::declare_open_table("plugins", cx);
        let source = "unknown = 1\n[plugins]\ntabs = 3\nother = 3\n";
        assert_eq!(Settings::load(source, cx).len(), 1);
        let problems = replace(Scopes::Both, vec![&TABS_SHOWN], cx);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("`plugins.tabs`"), "{problems:?}");
        assert!(replace(Scopes::Both, vec![&TABS_SHOWN], cx).is_empty());
    });
}

#[gpui::test]
fn a_setting_declared_after_its_file_was_read_has_the_files_value(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Settings::declare_open_table("plugins", cx);
        let source = "[plugins]\ntabs = false\n";
        assert_eq!(Settings::load(source, cx), Vec::<String>::new());
        assert!(TABS_SHOWN.get_in(Scope::Everywhere, cx));
        replace(Scopes::Both, vec![&TABS_SHOWN], cx);
        assert!(!TABS_SHOWN.get_in(Scope::Everywhere, cx));
        replace(Scopes::Both, Vec::new(), cx);
        assert!(TABS_SHOWN.get_in(Scope::Everywhere, cx));
        assert_eq!(cx.global::<Settings>().declared().count(), 0);
        assert_eq!(cx.global::<Settings>().source(), source);
    });
}

#[gpui::test]
fn a_setting_for_everyone_isnt_read_from_a_project(cx: &mut TestAppContext) {
    cx.update(|cx| {
        replace(Scopes::EverywhereOnly, vec![&TABS_SHOWN], cx);
        let problems = Settings::load_project(ProjectId(1), "plugins.tabs = false\n", cx);
        assert_eq!(problems, ["`plugins.tabs` can't be set for one project"]);
        assert!(TABS_SHOWN.get_in(Scope::Project(ProjectId(1)), cx));
        assert_eq!(
            Settings::load("plugins.tabs = false\n", cx),
            Vec::<String>::new()
        );
        assert!(!TABS_SHOWN.get_in(Scope::Project(ProjectId(1)), cx));
    });
}

#[gpui::test]
fn a_renamed_setting_is_read_by_its_old_key_until_its_changed(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Settings::declare_renamed("tabs.shown", TABS_SHOWN.key, cx);
        replace(Scopes::Both, vec![&TABS_SHOWN], cx);
        let old = "[tabs]\nshown = false\n";
        assert_eq!(Settings::load(old, cx), Vec::<String>::new());
        assert!(!TABS_SHOWN.get_in(Scope::Everywhere, cx));
        Settings::load(&format!("{old}[plugins]\ntabs = true\n"), cx);
        assert!(TABS_SHOWN.get_in(Scope::Everywhere, cx));

        Settings::load(old, cx);
        TABS_SHOWN.set(true, cx);
        assert!(TABS_SHOWN.get_in(Scope::Everywhere, cx));
        assert_eq!(cx.global::<Settings>().source(), "");
    });
}
