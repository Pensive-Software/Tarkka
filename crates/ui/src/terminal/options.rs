//! The Terminal settings: whether the shell or Tarkka gets a Ctrl key first while a terminal has
//! the focus.

use gpui::App;
use serde::{Deserialize, Serialize};
use settings::{AnySetting, Category, Choice, Control, Page, Setting, Settings};

pub(crate) static CATEGORY: Category = Category::new("Terminal", "Keys");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CtrlKeys {
    /// Every Ctrl key goes to the shell, as in a terminal on its own.
    Shell,
    /// Tarkka's shortcuts win, and the shell gets the rest.
    Tarkka,
}

pub(crate) static CTRL_KEYS: Setting<CtrlKeys> = Setting {
    key: "terminal.ctrl_keys",
    name: "Ctrl keys",
    description: "Shell first sends the shell every Ctrl key, such as Ctrl P and Ctrl Enter, as a \
                  terminal on its own would. Tarkka first keeps Tarkka's shortcuts, and the shell \
                  gets the rest. Ctrl Shift keys stay with Tarkka either way",
    default: CtrlKeys::Shell,
    control: Control::Segmented(&|_, _| {
        vec![
            Choice::new(CtrlKeys::Shell, "Shell first"),
            Choice::new(CtrlKeys::Tarkka, "Tarkka first"),
        ]
    }),
};

/// Declares the Terminal settings, for an app that can run a shell.
pub fn declare_settings(cx: &mut App) {
    let settings: [&'static dyn AnySetting; 1] = [&CTRL_KEYS];
    Settings::declare(Page::new(&CATEGORY, "Keys"), settings, cx);
}
