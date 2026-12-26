//! Draws a view on the headless renderer and captures it, without opening a window.

use std::{
    cell::Cell,
    sync::{Arc, OnceLock},
    thread,
};

use gpui::{
    AnyView, App, Context, Entity, IntoElement, Pixels, PlatformHeadlessRenderer,
    PlatformTextSystem, Render, Result, Size, TestAppContext, Window,
};
use image::RgbaImage;

/// How many frames a view gets to settle, for one that asks for the next in every frame.
const MOST_FRAMES: usize = 10;

/// Captures the window at twice its size. Panics in a `#[test]`.
pub(crate) fn render_headless<V: Render>(
    size: Size<Pixels>,
    build_root: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<Option<RgbaImage>> {
    refuse_test_thread();
    let Some(renderer) = headless_renderer()? else {
        return Ok(None);
    };
    let renderer = Cell::new(Some(renderer));
    let mut cx = TestAppContext::builder()
        .with_text_system(text_system())
        .with_assets(Arc::new(assets::Assets))
        .with_renderer_factory(move || Ok(renderer.take()))
        .build();
    // The executor's clock holds still here, so with motion on each animation would draw its
    // first frame, such as a fade still clear. A mock shows where they settle.
    cx.update(|cx| {
        theme::init(cx);
        cx.set_reduce_motion(true);
    });
    let window = cx.open_headless_window(size, build_root)?;
    // Some views finish setting up on the next frames, once their layout is measured, such as
    // scrolling to a heading. The mock draws those frames too.
    for _ in 0..MOST_FRAMES {
        cx.run_until_parked();
        if !cx.run_frame() {
            break;
        }
    }
    cx.run_until_parked();
    let shot = cx.capture_screenshot(window.into())?;
    let (width, height) = (shot.size().width.into(), shot.size().height.into());
    Ok(RgbaImage::from_raw_bgra(width, height, shot.into_bytes()))
}

/// libtest runs each `#[test]` on a thread it names after the test. macOS can't render there, which
/// CI would only find out after a merge, so nowhere can. The main thread is named `main`, and
/// threads that render mocks have no name.
fn refuse_test_thread() {
    let thread = thread::current();
    let test = thread.name().filter(|name| *name != "main");
    assert!(
        test.is_none(),
        "{} renders in a #[test], which can't work on macOS. Make it a mock, and render it with \
         `cargo mocks`",
        test.unwrap_or_default()
    );
}

/// Gives the window a concrete root type.
pub(crate) struct Frame(pub AnyView);

impl Render for Frame {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

/// Built once and shared by every thread, because each platform built just for its text system
/// starts threads of its own and leaks them. macOS can build a platform only on the main thread,
/// so `render_mocks` renders only on that thread there.
fn text_system() -> Arc<dyn PlatformTextSystem> {
    static TEXT_SYSTEM: OnceLock<Arc<dyn PlatformTextSystem>> = OnceLock::new();
    TEXT_SYSTEM
        .get_or_init(|| gpui_platform::current_platform(TEXT_PLATFORM_HEADLESS).text_system())
        .clone()
}

/// A headless Windows platform has only a text system that lays text out but never draws a glyph,
/// so Windows takes the text system from a windowed platform. It opens no window.
const TEXT_PLATFORM_HEADLESS: bool = !cfg!(target_os = "windows");

#[cfg(not(target_os = "windows"))]
fn headless_renderer() -> Result<Option<Box<dyn PlatformHeadlessRenderer>>> {
    gpui_platform::current_headless_renderer()
}

/// gpui_platform has no Windows headless renderer, so Windows uses the wgpu one Linux uses.
#[cfg(target_os = "windows")]
fn headless_renderer() -> Result<Option<Box<dyn PlatformHeadlessRenderer>>> {
    Ok(Some(Box::new(
        gpui_renderer_wgpu::WgpuHeadlessRenderer::new()?,
    )))
}

#[cfg(test)]
mod tests;
