use std::{borrow::Cow, io, sync::Arc, time::Duration};

use gpui::{
    Bounds, DevicePixels, Font, FontId, FontMetrics, FontRun, GlyphId, LineLayout, Modifiers,
    MouseButton, NoopTextSystem, Pixels, PlatformTextSystem, RenderGlyphParams, Result, Size,
    TestAppContext, TestDispatcher, TextRenderingMode, point,
};
use theme::ThemeFonts;

use super::*;
use crate::test_support::px;

/// Has the theme's fonts and none of the system's, like a browser.
struct ThemeFontsOnly(NoopTextSystem);

impl PlatformTextSystem for ThemeFontsOnly {
    fn font_id(&self, font: &Font) -> Result<FontId> {
        let fonts = ThemeFonts::default_pair();
        if ![fonts.ui, fonts.code].contains(&font.family) {
            return Err(io::Error::other("not installed").into());
        }
        self.0.font_id(font)
    }

    fn add_fonts(&self, fonts: Vec<Cow<'static, [u8]>>) -> Result<()> {
        self.0.add_fonts(fonts)
    }

    fn all_font_names(&self) -> Vec<String> {
        self.0.all_font_names()
    }

    fn font_metrics(&self, font: FontId) -> FontMetrics {
        self.0.font_metrics(font)
    }

    fn typographic_bounds(&self, font: FontId, glyph: GlyphId) -> Result<Bounds<f32>> {
        self.0.typographic_bounds(font, glyph)
    }

    fn advance(&self, font: FontId, glyph: GlyphId) -> Result<Size<f32>> {
        self.0.advance(font, glyph)
    }

    fn glyph_for_char(&self, font: FontId, ch: char) -> Option<GlyphId> {
        self.0.glyph_for_char(font, ch)
    }

    fn glyph_raster_bounds(&self, glyph: &RenderGlyphParams) -> Result<Bounds<DevicePixels>> {
        self.0.glyph_raster_bounds(glyph)
    }

    fn rasterize_glyph(
        &self,
        glyph: &RenderGlyphParams,
        bounds: Bounds<DevicePixels>,
    ) -> Result<(Size<DevicePixels>, Vec<u8>)> {
        self.0.rasterize_glyph(glyph, bounds)
    }

    fn layout_line(&self, text: &str, size: Pixels, runs: &[FontRun]) -> LineLayout {
        self.0.layout_line(text, size, runs)
    }

    fn recommended_rendering_mode(&self, font: FontId, size: Pixels) -> TextRenderingMode {
        self.0.recommended_rendering_mode(font, size)
    }
}

struct Handle;

impl Render for Handle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("handle")
            .size_full()
            .with_tooltip(|_, cx| cx.new(|_| Words("tooltip")).into())
            .with_drag((), |(), _, _, cx| cx.new(|_| Words("dragged")))
    }
}

struct Words(&'static str);

impl Render for Words {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().debug_selector(|| self.0.into()).child(self.0)
    }
}

#[test]
fn what_is_drawn_apart_needs_none_of_the_systems_fonts() {
    let fonts = Arc::new(ThemeFontsOnly(NoopTextSystem::new()));
    let mut cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, fonts);
    cx.update(theme::init);
    let (_, cx) = cx.add_window_view(|_, _| Handle);
    let (from, to) = (point(px(10.), px(10.)), point(px(40.), px(40.)));

    cx.simulate_mouse_move(from, None, Modifiers::none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip").is_some());

    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    assert!(cx.debug_bounds("dragged").is_some());
}
