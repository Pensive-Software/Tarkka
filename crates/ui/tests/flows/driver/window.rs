//! One window, driven with keys, typing and clicks as a user drives it, and what it draws.

use std::{cell::Cell, collections::HashSet, path::PathBuf, rc::Rc, sync::Mutex, time::Duration};

use gpui::{
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, VisualTestContext, point,
};
use theme::ActiveTheme as _;

use super::Key;

pub struct Window {
    cx: VisualTestContext,
    /// Whether input waits for what it starts, such as a Git call, before the next. The app's
    /// windows share it.
    waits: Rc<Cell<bool>>,
}

/// A part of the window that can hold the keyboard focus, by the key context it binds keys in.
#[derive(Clone, Copy, Debug)]
pub enum Area {
    Palette,
    TrustDialog,
    Settings,
    Project,
    Terminal,
    Menu,
    #[cfg(feature = "mocks")]
    MockBrowser,
}

impl Area {
    fn key_context(self) -> &'static str {
        match self {
            Area::Palette => "CommandPalette",
            Area::TrustDialog => "TrustPrompt",
            Area::Settings => "SettingsView",
            Area::Project => "ProjectView",
            Area::Terminal => "Terminal",
            Area::Menu => "Menu",
            #[cfg(feature = "mocks")]
            Area::MockBrowser => "MockBrowser",
        }
    }
}

impl Window {
    pub(super) fn new(cx: VisualTestContext, waits: Rc<Cell<bool>>) -> Self {
        Self { cx, waits }
    }

    /// Presses `key` once.
    pub fn press(&mut self, key: Key) {
        let main = if cfg!(target_os = "macos") {
            "cmd-"
        } else {
            "ctrl-"
        };
        let keystrokes = key.keystrokes().replace("secondary-", main);
        for keystroke in keystrokes.split(' ') {
            self.send_keystroke(keystroke);
        }
    }

    /// Opens the palette, types `text` and presses Enter on the row it picks.
    pub fn pick_in_palette(&mut self, text: &str) {
        self.press(Key::OpenPalette);
        self.type_text(text);
        self.press(Key::Confirm);
    }

    /// Types `text` into whatever has the keyboard focus.
    pub fn type_text(&mut self, text: &str) {
        for character in text.split("").filter(|it| !it.is_empty()) {
            self.send_keystroke(character);
        }
    }

    fn send_keystroke(&mut self, keystroke: &str) {
        self.cx.update(|window, cx| {
            let os = cx.platform_info().os;
            let keystroke = Keystroke::parse_with_os(keystroke, os).expect("a keystroke");
            window.dispatch_keystroke(keystroke, cx);
        });
        self.settle();
    }

    fn send(&mut self, input: PlatformInput) {
        self.cx.update(|window, cx| {
            window.dispatch_event(input, cx);
        });
        self.settle();
    }

    /// Runs what the last input started, unless the app is acting before Git answers.
    fn settle(&mut self) {
        if self.waits.get() {
            self.cx.run_until_parked();
        }
    }

    /// Clicks the middle of what's drawn as `selector`.
    pub fn click(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.click_at(at);
    }

    /// Clicks `selector` near its start, clear of any button at its end.
    pub fn click_start(&mut self, selector: &str) {
        let bounds = self.bounds(selector);
        let height = bounds.size.height;
        self.click_at(bounds.origin + point(height, height / 2.));
    }

    /// Clicks `selector` `x`, `y` pixels in from its top left corner.
    pub fn click_inside(&mut self, selector: &str, x: f32, y: f32) {
        let bounds = self.bounds(selector);
        #[expect(clippy::disallowed_methods, reason = "a place in window pixels")]
        let at = bounds.origin + point(gpui::px(x), gpui::px(y));
        self.click_at(at);
    }

    /// Clicks at `x`, `y` in window pixels, such as on an empty part of the window.
    pub fn click_at_pixels(&mut self, x: f32, y: f32) {
        #[expect(clippy::disallowed_methods, reason = "a place in window pixels")]
        let at = point(gpui::px(x), gpui::px(y));
        self.click_at(at);
    }

    /// Clicks the middle of what's drawn as `selector` with the right button.
    pub fn right_click(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.press_at(at, MouseButton::Right);
    }

    /// Rests the pointer on the middle of what's drawn as `selector`.
    pub fn hover(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.move_to(at, None);
    }

    /// Turns the wheel over `selector` by `lines`, down for a positive count, and waits out the
    /// glide that eases the scroll.
    pub fn scroll(&mut self, selector: &str, lines: f32) {
        let at = self.bounds(selector).center();
        self.move_to(at, None);
        self.send(PlatformInput::Scroll(ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(0., -lines)),
            ..ScrollEvent::default()
        }));
        self.wait(Duration::from_millis(300));
    }

    fn click_at(&mut self, at: Point<Pixels>) {
        self.press_at(at, MouseButton::Left);
    }

    fn press_at(&mut self, at: Point<Pixels>, button: MouseButton) {
        self.move_to(at, None);
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        }));
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
        }));
    }

    fn move_to(&mut self, at: Point<Pixels>, pressed: Option<MouseButton>) {
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position: at,
            pressed_button: pressed,
            modifiers: Modifiers::none(),
        }));
    }

    /// The text on the clipboard.
    pub fn clipboard(&mut self) -> Option<String> {
        self.cx.read_from_clipboard().and_then(|item| item.text())
    }

    /// Makes the window `width` by `height` window pixels.
    pub fn resize(&mut self, width: f32, height: f32) {
        #[expect(
            clippy::disallowed_methods,
            reason = "a window's size is in window pixels"
        )]
        let size = gpui::size(gpui::px(width), gpui::px(height));
        self.cx.simulate_resize(size);
        self.settle();
    }

    /// Whether the window draws something as `selector`. Selectors that name what's drawn in
    /// it are written `role:text`, such as `toast:Cloned tarkka-copy`.
    pub fn shows(&mut self, selector: &str) -> bool {
        self.settle();
        self.cx.debug_bounds(intern(selector)).is_some()
    }

    /// How many things are drawn as `{prefix}0`, `{prefix}1` and on, such as the palette's
    /// `palette-entry-` rows.
    pub fn count(&mut self, prefix: &str) -> usize {
        (0..)
            .find(|index| !self.shows(&format!("{prefix}{index}")))
            .unwrap_or_default()
    }

    fn bounds(&mut self, selector: &str) -> gpui::Bounds<Pixels> {
        self.settle();
        let bounds = self.cx.debug_bounds(intern(selector));
        bounds.unwrap_or_else(|| panic!("nothing is drawn as `{selector}`"))
    }

    /// Whether the keyboard focus is in `area`, so what's typed goes there.
    pub fn focus_is_in(&mut self, area: Area) -> bool {
        self.settle();
        let contexts = self.cx.update(|window, _| window.context_stack());
        contexts
            .iter()
            .any(|context| context.contains(area.key_context()))
    }

    /// Lets `duration` pass a frame at a time, as a 120 Hz display would draw it, so what waits
    /// for a timer or the next frame runs.
    pub fn wait(&mut self, duration: Duration) {
        const FRAME: Duration = Duration::from_micros(8_333);
        let mut passed = Duration::ZERO;
        while passed < duration {
            let frame = FRAME.min(duration - passed);
            self.cx.executor().advance_clock(frame);
            self.cx.update(|window, cx| {
                window.simulate_next_frame(cx);
            });
            self.cx.run_until_parked();
            passed += frame;
        }
    }

    /// Makes this the window the user is looking at.
    pub fn activate(&mut self) {
        self.cx.update(|window, _| window.activate_window());
        self.cx.run_until_parked();
    }

    /// Moves the user's attention to another app.
    pub fn deactivate(&mut self) {
        self.cx.deactivate_window();
        self.cx.run_until_parked();
    }

    /// Whether the window asked the system for a folder to open.
    pub fn asked_for_a_folder(&mut self) -> bool {
        self.cx.did_prompt_for_paths()
    }

    /// Answers the system's folder picker with `folder`.
    pub fn pick_folder(&mut self, folder: &str) {
        let folder = PathBuf::from(folder);
        self.cx
            .simulate_path_prompt_response(|_| Some(vec![folder]));
        self.settle();
    }

    /// The name of the theme the window draws with.
    pub fn theme(&mut self) -> String {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        self.cx.update(|_, cx| cx.theme().name.to_string())
    }

    /// How large the window draws text, which the zoom keys change.
    pub fn text_size(&mut self) -> Pixels {
        self.cx.update(|window, _| window.rem_size())
    }

    /// How tall the window draws a row of a list, which the density changes.
    #[cfg(feature = "mocks")]
    pub fn row_height(&mut self) -> theme::Dp {
        self.cx.update(|_, cx| cx.density().row_height)
    }
}

/// `selector` as GPUI's lookup wants it, kept for the rest of the test run. Selectors that name
/// drawn text are built at run time, and each is kept once.
fn intern(selector: &str) -> &'static str {
    static KEPT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let kept = kept.get_or_insert_with(HashSet::new);
    if let Some(selector) = kept.get(selector) {
        return selector;
    }
    let selector: &'static str = Box::leak(selector.into());
    kept.insert(selector);
    selector
}
