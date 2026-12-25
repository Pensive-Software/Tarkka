use gpui::TestAppContext;
use std::path::PathBuf;

use settings::{AnySetting, ControlState, EditTarget, Note};

use super::*;
use crate::{ActiveTheme, Dp};

#[gpui::test]
fn code_size_follows_density_until_it_is_set(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        let label = |cx: &App| match CODE_SIZE.state(Scope::Everywhere, cx) {
            ControlState::Stepper { label, .. } => label.to_string(),
            state => panic!("code size shows {state:?}"),
        };
        let size_of = |preset: DensityPreset| preset.density().code.size.0 as u32;
        let calm = size_of(DensityPreset::Calm);
        let dense = size_of(DensityPreset::Dense);
        assert_ne!(
            calm, dense,
            "the presets need different code sizes to tell apart"
        );
        assert_eq!(label(cx), format!("{calm} px"));

        CODE_SIZE.step(1, Scope::Everywhere.into(), cx);
        apply(cx);
        assert_eq!(CODE_SIZE.get_in(Scope::Everywhere, cx), Some(calm + 1));
        assert_eq!(cx.density().code.size, Dp((calm + 1) as f32));

        CODE_SIZE.step(-1, Scope::Everywhere.into(), cx);
        assert_eq!(CODE_SIZE.get_in(Scope::Everywhere, cx), None);
        DENSITY.set(DensityPreset::Dense, cx);
        assert_eq!(label(cx), format!("{dense} px"));
    });
}

#[gpui::test]
fn the_file_can_name_any_code_size_in_range(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        for density in ["calm", "dense"] {
            for size in [10, 12, 14, 24] {
                let source = format!("density = \"{density}\"\ncode_size = {size}\n");
                assert!(Settings::load(&source, cx).is_empty(), "{source}");
                assert_eq!(CODE_SIZE.get_in(Scope::Everywhere, cx), Some(size));
            }
        }
        assert!(Settings::load("code_size = 14\n", cx).is_empty());
        assert_eq!(
            CODE_SIZE.state(Scope::Everywhere, cx),
            ControlState::Stepper {
                label: "14 px".into(),
                can_decrease: true,
                can_increase: true,
            }
        );
        for size in [9, 25] {
            let problems = Settings::load(&format!("code_size = {size}\n"), cx);
            assert_eq!(problems.len(), 1, "{problems:?}");
            assert!(
                problems[0].contains("expected one of 10, 11"),
                "{problems:?}"
            );
            assert_eq!(CODE_SIZE.get_in(Scope::Everywhere, cx), None);
        }
    });
}

#[gpui::test]
fn code_colors_replace_only_the_syntax_roles(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        CODE_COLORS.set(Some("tarkka-light".into()), cx);
        assert!(apply(cx).is_empty());
        let light = Theme::tarkka_light().colors;
        let dark = Theme::tarkka_dark().colors;
        assert_eq!(cx.theme().colors.syntax.keyword, light.syntax.keyword);
        assert_eq!(cx.theme().colors.surface_app, dark.surface_app);
    });
}

#[gpui::test]
fn code_colors_for_the_other_kind_of_theme_come_last_with_a_warning(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        let ControlState::Select {
            options, sections, ..
        } = CODE_COLORS.state(Scope::Everywhere, cx)
        else {
            panic!("code colors is a select");
        };
        assert_eq!(
            options,
            [
                "From the theme",
                "Tarkka Dark",
                "Tarkka Light",
                "Tarkka Paper"
            ]
        );
        assert_eq!(sections, [(2, "Made for light themes".into())]);
        assert_eq!(CODE_COLORS.note(Scope::Everywhere, cx), None);
        CODE_COLORS.set(Some("tarkka-paper".into()), cx);
        assert_eq!(
            CODE_COLORS.note(Scope::Everywhere, cx),
            Some(Note::Warning(
                "Made for light themes, so contrast might be harmed".into()
            ))
        );
    });
}

#[gpui::test]
fn a_copy_of_the_theme_extends_it_under_a_free_name(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        cx.default_global::<UserThemes>()
            .load([("tarkka-dark-copy".to_string(), String::new())], None);
        let copy = copy_of_theme(Scope::Everywhere, cx);
        assert_eq!(copy.key, "tarkka-dark-copy-2");
        let (file, problems) = crate::ThemeFile::from_toml(&copy.text).unwrap();
        assert!(problems.is_empty());
        assert_eq!(file.extends, Some("tarkka-dark".into()));
    });
}

#[gpui::test]
fn a_user_theme_says_where_its_file_is(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        let folder = PathBuf::from("/home/you/.config/tarkka/themes");
        cx.default_global::<UserThemes>()
            .load([("nord".to_string(), String::new())], Some(folder.clone()));
        assert_eq!(THEME.note(Scope::Everywhere, cx), None);
        THEME.set("nord".into(), cx);
        assert_eq!(
            THEME.note(Scope::Everywhere, cx),
            Some(Note::File {
                label: "Saved in".into(),
                path: folder.join("nord.toml"),
            })
        );
    });
}

#[gpui::test]
fn a_projects_themes_are_listed_and_set_only_in_that_project(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        cx.default_global::<UserThemes>().load_project(
            ProjectId(3),
            "team".into(),
            [("dusk".to_string(), String::new())],
            PathBuf::from("/code/team/.tarkka/themes"),
        );
        let options = |scope, cx: &App| match THEME.state(scope, cx) {
            ControlState::Select { options, .. } => options,
            state => panic!("theme shows {state:?}"),
        };
        let project = Scope::Project(ProjectId(3));
        assert!(!options(Scope::Everywhere, cx).contains(&"dusk".into()));
        let listed = options(project, cx);
        let dusk = listed.iter().position(|option| *option == "dusk").unwrap();
        let target = EditTarget {
            shown: project,
            edited: Scope::Everywhere,
        };
        THEME.choose(dusk, target, cx);
        assert_eq!(THEME.get_in(project, cx), "project/dusk");
        let copy = copy_of_theme(project, cx);
        assert_eq!(copy.key, "project/dusk-copy");
        assert_eq!(copy.project, Some(ProjectId(3)));
        assert_eq!(THEME.get_in(Scope::Everywhere, cx), "tarkka-dark");
    });
}

#[gpui::test]
fn a_missing_theme_is_reported_for_a_project_a_window_shows(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let window = cx.add_window(|_, _| gpui::Empty);
    window
        .update(cx, |_, window, cx| {
            Scope::Project(ProjectId(5)).show_in(window, cx)
        })
        .unwrap();
    cx.update(|cx| {
        Settings::load_project(ProjectId(5), "theme = \"typo\"\n", cx);
        assert_eq!(apply(cx), ["There's no theme named `typo`"]);
    });
}

#[gpui::test]
fn a_window_has_its_own_density_after_another_draws(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let window_on = |project, cx: &mut TestAppContext| {
        let window = cx.add_window(|_, _| gpui::Empty);
        window
            .update(cx, |_, window, cx| {
                Scope::Project(ProjectId(project)).show_in(window, cx)
            })
            .unwrap();
        window
    };
    let (dense, calm) = (window_on(1, cx), window_on(2, cx));
    let code_size = |window: gpui::WindowHandle<gpui::Empty>, cx: &mut TestAppContext| {
        window
            .update(cx, |_, window, cx| window.density(cx).code.size)
            .unwrap()
    };
    cx.update(|cx| {
        Settings::load_project(ProjectId(1), "density = \"dense\"\n", cx);
        apply(cx);
        install(Scope::Project(ProjectId(2)), cx);
    });
    let size_of = |preset: DensityPreset| preset.density().code.size;
    assert_eq!(code_size(dense, cx), size_of(DensityPreset::Dense));
    assert_eq!(code_size(calm, cx), size_of(DensityPreset::Calm));
    // What's installed wins for the window that drew last, as a mock sets it.
    cx.update(|cx| cx.set_global(DensityPreset::Dense.density()));
    assert_eq!(code_size(calm, cx), size_of(DensityPreset::Dense));
}

#[gpui::test]
fn themes_and_fonts_can_be_ones_the_lists_dont_have_yet(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::init(cx);
        let source = "theme = \"nord\"\n[fonts]\ncode = \"Fira Code\"\n";
        assert!(Settings::load(source, cx).is_empty());
        assert_eq!(
            THEME.get_in(Scope::Everywhere, cx),
            SharedString::from("nord")
        );
        assert_eq!(
            CODE_FONT.get_in(Scope::Everywhere, cx),
            Some("Fira Code".into())
        );
    });
}
