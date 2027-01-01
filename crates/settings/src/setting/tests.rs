use std::{cell::Cell, rc::Rc};

use gpui::TestAppContext;

use super::*;
use crate::SelectAction;

static STEPS: Setting<u32> = Setting {
    key: "steps",
    name: "Steps",
    description: "",
    default: 2,
    control: Control::Stepper(&|_, _| {
        (1..=3)
            .map(|step| Choice::new(step, step.to_string()))
            .collect()
    }),
};

static FONT: Setting<Option<SharedString>> = Setting {
    key: "font",
    name: "Font",
    description: "",
    default: None,
    control: Control::OpenSelect(&|_, _| vec![Choice::new(None, "From the theme")]),
};

#[test]
fn a_project_only_category_shows_the_project_whichever_way_the_switch_is() {
    let both = Category::new("Both", "Either scope");
    let only = Category::new("Only", "A project's").project_only();
    let project = Some(ProjectId(4));
    assert_eq!(
        both.shown_in(Scope::Everywhere, project),
        Some(Scope::Everywhere)
    );
    assert_eq!(
        only.shown_in(Scope::Everywhere, project),
        Some(Scope::Project(ProjectId(4)))
    );
    assert_eq!(only.shown_in(Scope::Everywhere, None), None);
}

#[test]
fn an_everywhere_only_category_shows_everyones_whichever_way_the_switch_is() {
    let everywhere = Category::new("Machine", "Everyone's").everywhere_only();
    for (chosen, project) in [
        (Scope::Project(ProjectId(4)), Some(ProjectId(4))),
        (Scope::Everywhere, Some(ProjectId(4))),
        (Scope::Everywhere, None),
    ] {
        assert_eq!(
            everywhere.shown_in(chosen, project),
            Some(Scope::Everywhere)
        );
    }
}

#[gpui::test]
fn a_select_shows_a_value_outside_its_choices_as_written(cx: &mut TestAppContext) {
    cx.update(|cx| {
        FONT.set(Some("Fira Code".into()), cx);
        assert_eq!(
            FONT.state(Scope::Everywhere, cx),
            ControlState::Select {
                label: "Fira Code".into(),
                options: vec!["From the theme".into()],
                selected: None,
                sections: Vec::new(),
                actions: Vec::new(),
            }
        );
    });
}

static LOCAL: Setting<u32> = Setting {
    key: "local",
    name: "Local",
    description: "",
    default: 1,
    control: Control::OpenSelect(&|_, _| {
        vec![
            Choice::new(1, "One"),
            Choice::new(2, "Two").only_in(Scope::Project(ProjectId(3))),
            Choice::new(3, "Three"),
        ]
    }),
};

#[gpui::test]
fn stepping_passes_over_choices_for_another_scope(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let project = Scope::Project(ProjectId(3));
        LOCAL.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(LOCAL.get_in(Scope::Everywhere, cx), 3);
        assert_eq!(
            cx.global::<Settings>().owner(project, "local"),
            Scope::Everywhere
        );
        LOCAL.step(-1, Scope::Everywhere.into(), cx);
        LOCAL.step(1, project.into(), cx);
        assert_eq!(LOCAL.get_in(project, cx), 2);
        assert_eq!(LOCAL.get_in(Scope::Everywhere, cx), 1);
    });
}

static SWATCH: Setting<u32> = Setting {
    key: "swatch",
    name: "Swatch",
    description: "",
    default: 1,
    control: Control::OpenSelect(&|_, _| {
        vec![
            Choice::new(1, "Ink"),
            Choice::new(2, "Moss").section("Faint"),
            Choice::new(3, "Fog")
                .section("Faint")
                .warning("Hard to read"),
            Choice::new(4, "Snow").section("Bright"),
        ]
    }),
};

#[gpui::test]
fn a_select_groups_its_sections_and_warns_about_the_held_choice(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let ControlState::Select { sections, .. } = SWATCH.state(Scope::Everywhere, cx) else {
            panic!("a select's state");
        };
        assert_eq!(sections, [(1, "Faint".into()), (3, "Bright".into())]);
        assert_eq!(SWATCH.note(Scope::Everywhere, cx), None);
        SWATCH.set(3, cx);
        assert_eq!(
            SWATCH.note(Scope::Everywhere, cx),
            Some(Note::Warning("Hard to read".into()))
        );
    });
}

#[gpui::test]
fn a_select_lists_and_runs_the_actions_added_for_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let ran = Rc::new(Cell::new(false));
        let action = SelectAction {
            icon: "copy",
            label: |_, _| "Copy".into(),
            run: Rc::new({
                let ran = ran.clone();
                move |_, _| ran.set(true)
            }),
        };
        Settings::add_action(FONT.key, action, cx);
        let ControlState::Select { actions, .. } = FONT.state(Scope::Everywhere, cx) else {
            panic!("a select's state");
        };
        assert_eq!(actions, [("copy", "Copy".into())]);
        FONT.run_action(0, Scope::Everywhere.into(), cx);
        assert!(ran.get());
    });
}

#[gpui::test]
fn a_project_reads_its_own_value_then_the_users(cx: &mut TestAppContext) {
    cx.update(|cx| {
        STEPS.set(1, cx);
        STEPS.set_in(3, Scope::Project(ProjectId(7)), cx);
        assert_eq!(STEPS.get_in(Scope::Project(ProjectId(7)), cx), 3);
        assert_eq!(STEPS.get_in(Scope::Project(ProjectId(8)), cx), 1);
        assert_eq!(STEPS.get_in(Scope::Everywhere, cx), 1);
    });
}

#[gpui::test]
fn an_edit_in_a_project_keeps_only_what_differs_from_the_users(cx: &mut TestAppContext) {
    cx.update(|cx| {
        STEPS.set(1, cx);
        STEPS.set_in(3, Scope::Project(ProjectId(7)), cx);
        let settings = cx.global::<Settings>();
        assert_eq!(settings.project_source(ProjectId(7)), Some("steps = 3\n"));
        assert_eq!(settings.source(), "steps = 1\n");
        assert_eq!(
            STEPS.changed_from(Scope::Project(ProjectId(7)), cx),
            Some("1".into())
        );

        STEPS.reset(Scope::Project(ProjectId(7)), cx);
        assert_eq!(STEPS.get_in(Scope::Project(ProjectId(7)), cx), 1);
        assert_eq!(STEPS.changed_from(Scope::Project(ProjectId(7)), cx), None);
        assert_eq!(
            cx.global::<Settings>().project_source(ProjectId(7)),
            Some("")
        );
    });
}

static SHOWN: Setting<bool> = Setting {
    key: "shown",
    name: "Shown",
    description: "",
    default: true,
    control: Control::Toggle,
};

#[gpui::test]
fn a_toggle_flips_between_its_two_choices(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert_eq!(
            SHOWN.state(Scope::Everywhere, cx),
            ControlState::Toggle(true)
        );
        SHOWN.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(
            SHOWN.state(Scope::Everywhere, cx),
            ControlState::Toggle(false)
        );
        assert_eq!(SHOWN.changed_from(Scope::Everywhere, cx), Some("On".into()));
        SHOWN.step(-1, Scope::Everywhere.into(), cx);
        assert!(SHOWN.get_in(Scope::Everywhere, cx));
    });
}

#[gpui::test]
fn a_listed_select_takes_only_its_choices_and_shows_while_told(cx: &mut TestAppContext) {
    let server: &'static Setting<String> = Box::leak(Box::new(Setting {
        key: "server",
        name: "Server",
        description: "",
        default: "one".into(),
        control: Control::Select(&|_, _| {
            vec![
                Choice::new("one".into(), "One"),
                Choice::new("two".into(), "Two"),
            ]
        }),
    }));
    let listed = ShownWhen {
        setting: server,
        when: Box::new(|scope, cx| SHOWN.get_in(scope, cx)),
    };
    cx.update(|cx| {
        assert!(listed.check(&"two".into(), Scope::Everywhere, cx).is_ok());
        assert_eq!(
            listed.check(&"three".into(), Scope::Everywhere, cx),
            Err(r#"expected one of "one", "two""#.to_string())
        );
        listed.choose(1, Scope::Everywhere.into(), cx);
        assert_eq!(server.get_in(Scope::Everywhere, cx), "two");
        assert!(listed.shown(Scope::Everywhere, cx));
        SHOWN.set(false, cx);
        assert!(!listed.shown(Scope::Everywhere, cx));
    });
}

static LEVEL: Setting<u32> = Setting {
    key: "level",
    name: "Level",
    description: "",
    default: 5,
    control: Control::Switch(|_, _| [Choice::new(1, "Low"), Choice::new(2, "High")]),
};

#[gpui::test]
fn a_switch_over_numbers_starts_from_off_when_its_default_isnt_listed(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert_eq!(
            LEVEL.state(Scope::Everywhere, cx),
            ControlState::Toggle(false)
        );
        LEVEL.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(LEVEL.get_in(Scope::Everywhere, cx), 1);
        LEVEL.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(
            LEVEL.state(Scope::Everywhere, cx),
            ControlState::Toggle(true)
        );
    });
}

static LIMIT: Setting<Option<u32>> = Setting {
    key: "limit",
    name: "Limit",
    description: "",
    default: Some(3),
    control: Control::Stepper(&|_, _| vec![Choice::new(None, "None"), Choice::new(Some(3), "3")]),
};

#[gpui::test]
fn setting_none_over_a_default_goes_back_to_the_default(cx: &mut TestAppContext) {
    cx.update(|cx| {
        LIMIT.set(Some(9), cx);
        LIMIT.set(None, cx);
        assert_eq!(LIMIT.get_in(Scope::Everywhere, cx), Some(3));
        assert_eq!(cx.global::<Settings>().source(), "");
    });
}

static SIZE: Setting<Option<u32>> = Setting {
    key: "size",
    name: "Size",
    description: "",
    default: None,
    control: Control::Stepper(&|_, _| {
        vec![
            Choice::new(Some(1), "1 px"),
            Choice::new(None, "2 px").also(Some(2)),
            Choice::new(Some(3), "3 px"),
        ]
    }),
};

#[gpui::test]
fn a_value_a_choice_also_stands_for_shows_as_that_choice(cx: &mut TestAppContext) {
    cx.update(|cx| {
        SIZE.set(Some(2), cx);
        assert_eq!(
            SIZE.state(Scope::Everywhere, cx),
            ControlState::Stepper {
                label: "2 px".into(),
                can_decrease: true,
                can_increase: true,
            }
        );
        SIZE.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(SIZE.get_in(Scope::Everywhere, cx), Some(3));
        SIZE.step(-1, Scope::Everywhere.into(), cx);
        assert_eq!(SIZE.get_in(Scope::Everywhere, cx), None);
        assert!(SIZE.check(&2.into(), Scope::Everywhere, cx).is_ok());
        assert_eq!(
            SIZE.check(&4.into(), Scope::Everywhere, cx),
            Err("expected one of 1, 2, 3".to_string())
        );
    });
}

static LAYOUT: Setting<Option<u32>> = Setting {
    key: "layout",
    name: "Layout",
    description: "",
    default: None,
    control: Control::Segmented(&|_, _| {
        vec![
            Choice::new(Some(1), "One").also(None),
            Choice::new(Some(2), "Two"),
        ]
    }),
};

#[gpui::test]
fn scrolling_past_the_end_doesnt_set_what_was_unset(cx: &mut TestAppContext) {
    cx.update(|cx| {
        LAYOUT.step_clamped(-1, Scope::Everywhere.into(), cx);
        assert_eq!(LAYOUT.get_in(Scope::Everywhere, cx), None);
        LAYOUT.choose(0, Scope::Everywhere.into(), cx);
        assert_eq!(LAYOUT.get_in(Scope::Everywhere, cx), Some(1));
    });
}

static CACHE: Setting<Option<PathBuf>> = Setting {
    key: "cache",
    name: "Cache",
    description: "",
    default: None,
    control: Control::Folder {
        pick: Some,
        unset: |_, _| "The user's cache".into(),
    },
};

#[gpui::test]
fn a_folder_shows_what_the_default_stands_for_until_one_is_picked(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let unset = ControlState::Folder {
            label: "The user's cache".into(),
        };
        assert_eq!(CACHE.state(Scope::Everywhere, cx), unset);
        CACHE.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(CACHE.get_in(Scope::Everywhere, cx), None);

        let folder = PathBuf::from("cache");
        CACHE.pick_folder(folder.clone(), Scope::Everywhere, cx);
        assert_eq!(CACHE.get_in(Scope::Everywhere, cx), Some(folder));
        assert_eq!(
            CACHE.state(Scope::Everywhere, cx),
            ControlState::Folder {
                label: "cache".into(),
            }
        );
        assert_eq!(
            CACHE.changed_from(Scope::Everywhere, cx),
            Some("The user's cache".into())
        );
        assert!(
            CACHE
                .check(&"elsewhere".into(), Scope::Everywhere, cx)
                .is_ok()
        );
        CACHE.reset(Scope::Everywhere, cx);
        assert_eq!(CACHE.state(Scope::Everywhere, cx), unset);
    });
}

#[gpui::test]
fn a_stepper_stops_at_either_end(cx: &mut TestAppContext) {
    cx.update(|cx| {
        STEPS.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(STEPS.get_in(Scope::Everywhere, cx), 3);
        assert_eq!(
            STEPS.state(Scope::Everywhere, cx),
            ControlState::Stepper {
                label: "3".into(),
                can_decrease: true,
                can_increase: false,
            }
        );
        STEPS.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(STEPS.get_in(Scope::Everywhere, cx), 3);
        STEPS.step(-5, Scope::Everywhere.into(), cx);
        assert_eq!(STEPS.get_in(Scope::Everywhere, cx), 1);
    });
}

static ARGUMENTS: Setting<Vec<String>> = Setting {
    key: "arguments",
    name: "Arguments",
    description: "",
    default: Vec::new(),
    control: Control::Strings,
};

#[gpui::test]
fn a_list_holds_any_entries_and_a_project_can_have_none_of_everyones(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let project = Scope::Project(ProjectId(1));
        let entries = |scope, cx: &App| match ARGUMENTS.state(scope, cx) {
            ControlState::List { entries, .. } => entries,
            state => panic!("{state:?}"),
        };
        ARGUMENTS.set_entries(vec!["-q".into(), "-Pci".into()], Scope::Everywhere, cx);
        assert_eq!(entries(project, cx), ["-q", "-Pci"]);
        ARGUMENTS.set_entries(Vec::new(), project, cx);
        assert_eq!(entries(project, cx), Vec::<String>::new());
        assert_eq!(ARGUMENTS.changed_from(project, cx), Some("-q, -Pci".into()));
        ARGUMENTS.reset(project, cx);
        assert_eq!(entries(project, cx), ["-q", "-Pci"]);
        // It has no choices to step through.
        ARGUMENTS.step(1, Scope::Everywhere.into(), cx);
        assert_eq!(entries(Scope::Everywhere, cx), ["-q", "-Pci"]);

        let check = |value: toml::Value, cx: &App| ARGUMENTS.check(&value, Scope::Everywhere, cx);
        assert!(check(vec!["anything"].into(), cx).is_ok());
        assert!(check("-q".into(), cx).is_err());
    });
}
