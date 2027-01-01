use gpui::{
    Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, GlyphId, LineLayout, NoopTextSystem,
    PlatformTextSystem, RenderGlyphParams, Result, Size, TestAppContext, TestDispatcher,
    TextRenderingMode,
};
use std::{borrow::Cow, io, path::PathBuf, sync::Arc};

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

/// Finds the fonts in `found`, and lists only the first `listed` of them.
struct Installed {
    found: &'static [&'static str],
    listed: usize,
    drawing: NoopTextSystem,
}

impl PlatformTextSystem for Installed {
    fn font_id(&self, font: &Font) -> Result<FontId> {
        let found = self.found.iter().position(|family| font.family == *family);
        found
            .map(FontId)
            .ok_or_else(|| io::Error::other("not installed").into())
    }

    fn all_font_names(&self) -> Vec<String> {
        let listed = self.found[..self.listed].iter();
        listed.map(ToString::to_string).collect()
    }

    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.drawing.add_fonts(fonts)
    }

    fn font_metrics(&self, font: FontId) -> FontMetrics {
        self.drawing.font_metrics(font)
    }

    fn typographic_bounds(&self, font: FontId, glyph: GlyphId) -> Result<Bounds<f32>> {
        self.drawing.typographic_bounds(font, glyph)
    }

    fn advance(&self, font: FontId, glyph: GlyphId) -> Result<Size<f32>> {
        self.drawing.advance(font, glyph)
    }

    fn glyph_for_char(&self, font: FontId, ch: char) -> Option<GlyphId> {
        self.drawing.glyph_for_char(font, ch)
    }

    fn glyph_raster_bounds(&self, glyph: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.drawing.glyph_raster_bounds(glyph)
    }

    fn rasterize_glyph(
        &self,
        glyph: &RenderGlyphParams,
        bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.drawing.rasterize_glyph(glyph, bounds)
    }

    fn layout_line(&self, text: &str, size: Pixels, runs: &[FontRun]) -> LineLayout {
        self.drawing.layout_line(text, size, runs)
    }

    fn recommended_rendering_mode(&self, font: FontId, size: Pixels) -> TextRenderingMode {
        self.drawing.recommended_rendering_mode(font, size)
    }
}

fn with_fonts(found: &'static [&'static str], listed: usize) -> TestAppContext {
    let fonts = Arc::new(Installed {
        found,
        listed,
        drawing: NoopTextSystem::new(),
    });
    let cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, fonts);
    cx.update(crate::init);
    cx
}

#[test]
fn a_missing_font_gives_way_to_the_bundled_one_and_says_who_named_it() {
    let bundled = ThemeFonts::default_pair();
    // A browser has only the bundled fonts, so GPUI would panic if it looked for another. It panics
    // on a system with just one of its fallbacks too, if it no longer has that one.
    let browser: &[&str] = &["Inter"];
    for fonts in fonts::GPUI_FALLBACKS.chunks(1).chain([browser]) {
        with_fonts(fonts, 1).update(|cx| {
            let nord = "[fonts]\nui = \"Gone\"\n".to_string();
            cx.default_global::<UserThemes>()
                .load([("nord".to_string(), nord)], None);
            Settings::load("theme = \"nord\"\nfonts.code = \"Lost\"\n", cx);
            let problems = apply(cx);
            assert_eq!(problems.len(), 2, "{problems:?}");
            let blames = |who: &str, font: &str| {
                let mut problems = problems.iter();
                problems.any(|problem| problem.contains(who) && problem.contains(font))
            };
            assert!(blames("`nord`", "`Gone`"), "{problems:?}");
            assert!(blames("`fonts.code`", "`Lost`"), "{problems:?}");
            assert_eq!(cx.theme().fonts.ui, bundled.ui);
            assert_eq!(cx.theme().fonts.code, bundled.code);
        });
    }
}

#[test]
fn a_font_the_system_finds_without_listing_it_is_used() {
    with_fonts(&["Helvetica", "menlo"], 1).update(|cx| {
        Settings::load("fonts.code = \"menlo\"\n", cx);
        assert_eq!(apply(cx), Vec::<String>::new());
        assert_eq!(cx.theme().fonts.code, "menlo");
    });
}
