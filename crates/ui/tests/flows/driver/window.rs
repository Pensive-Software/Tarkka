//! One window, driven with keys, typing and clicks as a user drives it, and what it draws.

use std::{cell::Cell, collections::HashSet, path::PathBuf, rc::Rc, sync::Mutex, time::Duration};

use gpui::{
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, VisualTestContext, point,
};
use theme::ActiveTheme as _;

use super::{Key, px};

/// How many frames an input gets to settle, for a view that asks for the next in every frame.
const MOST_FRAMES: usize = 10;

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
    /// A file's text, in either half.
    Editor,
    Terminal,
    Menu,
    /// The conflict screen, whether or not its result has the keyboard.
    ConflictScreen,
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
            Area::Editor => "Editor",
            Area::Terminal => "Terminal",
            Area::Menu => "Menu",
            Area::ConflictScreen => "ConflictScreen",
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

    /// Runs what the last input started and draws the frames it asks for, unless the app is
    /// acting before Git answers.
    fn settle(&mut self) {
        if !self.waits.get() {
            return;
        }
        self.cx.run_until_parked();
        for _ in 0..MOST_FRAMES {
            if (self.cx).update(|window, cx| window.simulate_next_frame(cx)) == 0 {
                break;
            }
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
        let at = bounds.origin + point(px(x), px(y));
        self.click_at(at);
    }

    /// Clicks at `x`, `y` in window pixels, such as on an empty part of the window.
    pub fn click_at_pixels(&mut self, x: f32, y: f32) {
        let at = point(px(x), px(y));
        self.click_at(at);
    }

    /// Clicks the middle of what's drawn as `selector` with the right button.
    pub fn right_click(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.press_at(at, MouseButton::Right);
    }

    /// Right-clicks `selector` and picks `item` in the menu that opens.
    pub fn pick_in_menu(&mut self, selector: &str, item: &str) {
        self.right_click(selector);
        self.click(&format!("menu-item:{item}"));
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

    /// Which of the tabs named `names` are open in the half used last, then in the other half,
    /// each left to right. Without a split, the other half has none.
    pub fn tab_rows<'a>(&mut self, names: &[&'a str]) -> [Vec<&'a str>; 2] {
        let mut drawn = Vec::new();
        for name in names {
            let tab = format!("tab:{name}");
            if self.shows(&tab) {
                drawn.push((*name, self.bounds(&tab)));
            }
        }
        let in_order = |mut tabs: Vec<(&'a str, gpui::Bounds<Pixels>)>| {
            tabs.sort_by(|a, b| a.1.left().partial_cmp(&b.1.left()).unwrap());
            tabs.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
        };
        if !self.shows("first-half") {
            return [in_order(drawn), vec![]];
        }
        let first = self.bounds("first-half");
        let used_first = first.contains(&self.bounds("content").center());
        let (in_first, in_second) = (drawn.into_iter())
            .partition(|(_, tab): &(&str, gpui::Bounds<Pixels>)| first.contains(&tab.center()));
        match used_first {
            true => [in_order(in_first), in_order(in_second)],
            false => [in_order(in_second), in_order(in_first)],
        }
    }

    /// Whether the half used last shows the file `name`: its tab is the one shown, and the editor
    /// has the file.
    pub fn shows_file(&mut self, name: &str) -> bool {
        self.shows(&format!("tab-shown:{name}")) && self.shows(&format!("editor:{name}"))
    }

    /// Whether the half used last shows the page of everything uncommitted, with the file `name`
    /// the one being read.
    pub fn shows_page_at(&mut self, name: &str) -> bool {
        self.shows("tab-shown:Uncommitted") && self.shows(&format!("row-selected:{name}"))
    }

    /// Opens the file `name` in the editor from the Files panel, then goes back to the Changes
    /// panel, where a click on a file shows its page instead.
    pub fn open_in_editor(&mut self, name: &str) {
        self.press(Key::FilterFiles);
        self.type_text(name);
        self.click(&format!("row:{name}"));
        self.press(Key::FilterFiles);
        self.press(Key::SelectAll);
        self.press(Key::Backspace);
        self.click("rail:Changes");
    }

    /// Clicks `selector` twice, quickly enough to be a double-click.
    pub fn double_click(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.move_to(at, None);
        for click_count in [1, 2] {
            self.send(PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count,
                first_mouse: false,
            }));
            self.send(PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position: at,
                modifiers: Modifiers::none(),
                click_count,
            }));
        }
    }

    /// Clicks `selector` with the middle button.
    pub fn middle_click(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.press_at(at, MouseButton::Middle);
    }

    /// Drags `selector` to `to` and lets go there.
    pub fn drag(&mut self, selector: &str, to: Point<Pixels>) {
        self.pick_up(selector);
        self.drop_at(to);
    }

    /// Presses on `selector` and moves far enough to pick it up, holding it.
    pub fn pick_up(&mut self, selector: &str) {
        let at = self.bounds(selector).center();
        self.move_to(at, None);
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        }));
        self.move_to(at + point(px(5.), px(0.)), Some(MouseButton::Left));
    }

    /// Carries what's held to `at`, still holding it.
    pub fn carry_to(&mut self, at: Point<Pixels>) {
        self.move_to(at, Some(MouseButton::Left));
        self.move_to(at, Some(MouseButton::Left));
    }

    /// Carries what's held to `at` and lets go there.
    pub fn drop_at(&mut self, at: Point<Pixels>) {
        self.carry_to(at);
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
        }));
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
        let size = gpui::size(px(width), px(height));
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

    /// Where `selector` is drawn, in window pixels.
    pub fn bounds(&mut self, selector: &str) -> gpui::Bounds<Pixels> {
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
