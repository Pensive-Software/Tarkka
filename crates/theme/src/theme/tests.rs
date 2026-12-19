use super::*;
use gpui::rgb;

fn load(themes: &mut UserThemes, files: &[(&str, &str)]) -> Vec<String> {
    let files = files
        .iter()
        .map(|(name, source)| (name.to_string(), source.to_string()));
    themes.load(files, None)
}

fn themes(files: &[(&str, &str)]) -> (UserThemes, Vec<String>) {
    let mut themes = UserThemes::default();
    let problems = load(&mut themes, files);
    (themes, problems)
}

/// The theme a single file named `theme` makes, with no problems loading or building it.
fn theme(source: &str) -> Theme {
    let (themes, problems) = themes(&[("theme", source)]);
    assert_eq!(problems, Vec::<String>::new());
    let (theme, problems) = Theme::named("theme", &themes);
    assert_eq!(problems, Vec::<String>::new());
    theme
}

#[test]
fn built_in_themes_set_every_role_without_problems() {
    for built_in in BUILT_IN.iter().chain([&BLANK]) {
        let (_, problems) = ThemeFile::from_toml(built_in.source).unwrap();
        assert_eq!(problems, Vec::<String>::new(), "{}", built_in.key);
    }
    for built_in in &BUILT_IN {
        let (_, problems) = Theme::named(built_in.key, &UserThemes::default());
        assert_eq!(problems, Vec::<String>::new(), "{}", built_in.key);
    }
}

#[test]
fn a_theme_changes_only_the_roles_and_fonts_it_names() {
    let theme = theme(
        r##"
            [colors]
            text_muted = "#9a9a9a"

            [syntax]
            keyword = "#ffd2a8"

            [fonts]
            code = "Geist Mono"
            "##,
    );
    let base = Theme::tarkka_dark();
    assert_eq!(theme.colors.text_muted, rgb(0x9a9a9a).into());
    assert_eq!(theme.colors.syntax.keyword, rgb(0xffd2a8).into());
    assert_eq!(theme.colors.text, base.colors.text);
    assert_eq!(theme.colors.syntax.string, base.colors.syntax.string);
    assert_eq!(theme.fonts.code, SharedString::from("Geist Mono"));
    assert_eq!(theme.fonts.ui, base.fonts.ui);
}

#[test]
fn a_palette_entry_recolors_every_role_that_names_it() {
    let theme = theme("[palette]\ngray_11 = \"#cccccc\"\npurple = \"#aa00aa\"");
    assert_eq!(theme.colors.text, rgb(0xcccccc).into());
    assert_eq!(theme.colors.syntax.parameter, rgb(0xcccccc).into());
    assert_eq!(theme.colors.syntax.keyword, rgb(0xaa00aa).into());
    assert_eq!(
        theme.colors.text_strong,
        Theme::tarkka_dark().colors.text_strong
    );
}

#[test]
fn a_role_follows_the_palette_of_the_theme_extending_it() {
    let (themes, _) = themes(&[
        ("ink", "[colors]\ntext_muted = \"gray_12\""),
        (
            "ink-warm",
            "extends = \"ink\"\n[palette]\ngray_12 = \"#fff0dd\"",
        ),
    ]);
    let (theme, problems) = Theme::named("ink-warm", &themes);
    assert!(problems.is_empty());
    assert_eq!(theme.colors.text_muted, rgb(0xfff0dd).into());
}

#[test]
fn a_theme_applies_over_the_themes_it_extends() {
    let (themes, problems) = themes(&[
        (
            "nord",
            "[colors]\ntext = \"#111111\"\ntext_muted = \"#222222\"",
        ),
        (
            "nord-warm",
            "extends = \"nord\"\n[colors]\ntext_muted = \"#333333\"",
        ),
    ]);
    assert!(problems.is_empty());
    let (theme, problems) = Theme::named("nord-warm", &themes);
    assert!(problems.is_empty());
    assert_eq!(theme.name, SharedString::from("nord-warm"));
    assert_eq!(theme.colors.text, rgb(0x111111).into());
    assert_eq!(theme.colors.text_muted, rgb(0x333333).into());
    assert_eq!(
        theme.colors.surface_app,
        Theme::tarkka_dark().colors.surface_app
    );
}

#[test]
fn a_theme_can_extend_any_built_in_theme() {
    let theme = theme("extends = \"tarkka-light\"\n[colors]\ntext = \"#111111\"");
    assert_eq!(theme.colors.text, rgb(0x111111).into());
    assert_eq!(
        theme.colors.surface_app,
        Theme::tarkka_light().colors.surface_app
    );
}

#[test]
fn a_theme_extending_blank_takes_the_roles_it_leaves_out_from_tarkka_dark() {
    let (themes, _) = themes(&[("bare", "extends = \"blank\"")]);
    let (theme, problems) = Theme::named("bare", &themes);
    assert_eq!(theme.colors.shadow, Theme::tarkka_dark().colors.shadow);
    assert!(
        problems
            .iter()
            .any(|problem| problem.contains("`colors.shadow`")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|problem| problem.contains("`gray_1`")),
        "{problems:?}"
    );
}

#[test]
fn a_role_naming_a_missing_palette_entry_is_reported() {
    let (themes, _) = themes(&[("typo", "[colors]\ntext = \"grey_11\"")]);
    let (theme, problems) = Theme::named("typo", &themes);
    assert_eq!(theme.colors.text, Theme::tarkka_dark().colors.text);
    assert_eq!(
        problems[0],
        "`colors.text` names `grey_11`, which isn't a palette entry or a role"
    );
}

#[test]
fn a_role_naming_another_role_follows_it_unless_set() {
    let followed = theme("[syntax]\ncall = \"#123456\"\n[colors]\ntext_muted = \"accent_fg\"");
    assert_eq!(followed.colors.syntax.method_call, rgb(0x123456).into());
    assert_eq!(followed.colors.text_muted, followed.colors.accent_fg);
    let set = theme("[syntax]\ncall = \"#123456\"\nmethod_call = \"#654321\"");
    assert_eq!(set.colors.syntax.method_call, rgb(0x654321).into());
}

#[test]
fn a_role_can_fade_a_name() {
    let theme = theme("[colors]\nselection = \"accent_solid 50%\"");
    let colors = &theme.colors;
    // Roles resolve to 8-bit hex, so a worked-out color rounds to the nearest step.
    let close = |a: Hsla, b: Hsla| {
        let (a, b) = (gpui::Rgba::from(a), gpui::Rgba::from(b));
        [a.r - b.r, a.g - b.g, a.b - b.b, a.a - b.a]
            .iter()
            .all(|channel| channel.abs() <= 1. / 255.)
    };
    assert!(close(colors.selection, colors.accent_solid.opacity(0.5)));
}

#[test]
fn a_value_that_isnt_a_color_or_name_is_reported() {
    let (_, problems) =
        ThemeFile::from_toml("[colors]\nselection = \"accent_solid lots\"").unwrap();
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("`colors.selection` is ignored because"));
}

#[test]
fn a_loop_of_roles_naming_each_other_is_reported() {
    let (themes, _) = themes(&[(
        "loop",
        "[syntax]\ncall = \"method_call\"\nmethod_call = \"call\"",
    )]);
    let (theme, problems) = Theme::named("loop", &themes);
    assert_eq!(
        theme.colors.syntax.call,
        Theme::tarkka_dark().colors.syntax.call
    );
    assert!(
        problems.contains(&"`syntax.call` names roles that lead back to it".to_string()),
        "{problems:?}"
    );
}

#[test]
fn each_project_finds_its_own_themes_by_the_same_name() {
    let mut themes = UserThemes::default();
    let mut share = |project: usize, text: &str| {
        let files = [
            ("base", format!("[colors]\ntext = \"{text}\"")),
            ("dusk", "extends = \"project/base\"".into()),
        ]
        .map(|(name, text)| (name.to_string(), text));
        let folder = PathBuf::from(format!("/{project}/.tarkka/themes"));
        let problems = themes.load_project(project, "app".into(), files, folder);
        assert!(problems.is_empty(), "{problems:?}");
    };
    share(3, "#111111");
    share(4, "#222222");
    for (project, text) in [(3, 0x111111), (4, 0x222222)] {
        let scope = Scope::Project(project);
        let (theme, problems) = Theme::named_in(scope, "project/dusk", &themes);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(theme.colors.text, rgb(text).into());
        let file = format!("/{project}/.tarkka/themes/dusk.toml");
        let folder = themes.folders(scope).last().unwrap();
        assert_eq!(folder.path("project/dusk"), Some(file.into()));
    }
    let (_, problems) = Theme::named("project/dusk", &themes);
    assert_eq!(problems, ["There's no theme named `project/dusk`"]);
}

#[test]
fn a_projects_theme_can_extend_the_built_in_theme_its_named_like() {
    let mut themes = UserThemes::default();
    let text = "extends = \"tarkka-light\"\n[colors]\ntext = \"#111111\"";
    let files = [("tarkka-light".to_string(), text.to_string())];
    themes.load_project(3, "app".into(), files, "/app".into());
    let scope = Scope::Project(3);
    let (theme, problems) = Theme::named_in(scope, "project/tarkka-light", &themes);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(theme.colors.text, rgb(0x111111).into());
    assert!(theme.colors.is_light());
}

#[test]
fn a_projects_theme_keeps_its_last_good_version_too() {
    let mut themes = UserThemes::default();
    for text in ["[colors]\ntext = \"#111111\"", "[colors"] {
        let files = [("dusk".to_string(), text.to_string())];
        themes.load_project(3, "app".into(), files, "/app".into());
    }
    let (theme, problems) = Theme::named_in(Scope::Project(3), "project/dusk", &themes);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(theme.colors.text, rgb(0x111111).into());
}

#[test]
fn a_file_named_like_a_built_in_theme_is_skipped() {
    for name in ["tarkka-light", "blank"] {
        let (themes, problems) = themes(&[(name, "[colors]\ntext = \"#111111\"")]);
        assert_eq!(problems.len(), 1);
        let (theme, _) = Theme::named("tarkka-light", &themes);
        assert_eq!(theme.colors.text, Theme::tarkka_light().colors.text);
    }
}

#[test]
fn a_loop_of_themes_stops_with_a_problem() {
    let (themes, _) = themes(&[("a", "extends = \"b\""), ("b", "extends = \"a\"")]);
    let (_, problems) = Theme::named("a", &themes);
    assert_eq!(problems.len(), 1);
}

#[test]
fn a_missing_theme_falls_back_to_the_default() {
    let (theme, problems) = Theme::named("nord", &UserThemes::default());
    assert_eq!(theme.name, Theme::tarkka_dark().name);
    assert_eq!(problems, ["There's no theme named `nord`"]);
}

#[test]
fn typos_and_bad_colors_are_reported_and_left_out() {
    let (file, problems) = ThemeFile::from_toml(
        r##"
            [palette]
            gray_1 = "dark"

            [colors]
            text_mute = "#9a9a9a"
            text = "#zzz"
            border = "#353535"

            [syntax]
            keywrd = "purple"
            "##,
    )
    .unwrap();
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert!(problems[0].starts_with("`palette.gray_1` is ignored because"));
    assert_eq!(problems[1], "`colors.text_mute` isn't a theme key");
    assert!(problems[2].starts_with("`colors.text` is ignored because"));
    assert_eq!(problems[3], "`syntax.keywrd` isn't a theme key");
    assert!(file.palette.is_empty());
    assert!(!file.colors.contains_key("text"));
    assert!(file.colors.contains_key("border"));
}

#[test]
fn a_bad_top_level_value_is_left_out_and_the_rest_applies() {
    let (file, problems) = ThemeFile::from_toml(
        "extends = 5
[colors]
text = \"#111111\"",
    )
    .unwrap();
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with("`extends` is ignored because"));
    assert!(file.extends.is_none());
    assert!(file.colors.contains_key("text"));
}

#[test]
fn a_theme_file_that_isnt_valid_toml_keeps_its_last_good_version() {
    let (mut themes, _) = themes(&[("nord", "[colors]\ntext = \"#111111\"")]);
    let problems = load(&mut themes, &[("nord", "[colors")]);
    assert_eq!(problems.len(), 1);
    let (theme, _) = Theme::named("nord", &themes);
    assert_eq!(theme.colors.text, rgb(0x111111).into());
}
