//! The Tabs settings: whether what opens in the main view gets a tab, whether the path row shows
//! under the tabs, and whether Shift click closes a tab.

use gpui::App;
use serde::{Deserialize, Serialize};
use settings::{AnySetting, Choice, Control, Page, Setting, Settings};

use crate::editor;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabsMode {
    /// Each file and the terminal in a tab of its own.
    PerFile,
    /// A file in one tab that the next file takes, until it's typed in or its tab is
    /// double-clicked.
    Preview,
    /// One thing at a time, with no tab row.
    Off,
}

pub(crate) static TABS: Setting<TabsMode> = Setting {
    key: "editor.tabs",
    name: "Tabs",
    description: "A tab per file opens each file and the terminal in a tab of its own. Preview \
                  opens a file in one tab that the next file replaces, until you type in it or \
                  double-click its tab. Off shows one thing at a time, with no tab row",
    default: TabsMode::PerFile,
    control: Control::Segmented(|_, _| {
        vec![
            Choice::new(TabsMode::PerFile, "A tab per file"),
            Choice::new(TabsMode::Preview, "Preview"),
            Choice::new(TabsMode::Off, "Off"),
        ]
    }),
};

pub(crate) static PATH_ROW: Setting<bool> = Setting {
    key: "editor.path_row",
    name: "Path row",
    description: "Shows the file's folders and the symbol you picked under the tabs. Without it, \
                  the file's controls sit at the end of the tab row, and resting on a tab shows \
                  its path. Always on while tabs are off",
    default: true,
    control: Control::Toggle,
};

pub(crate) static SHIFT_CLOSES: Setting<bool> = Setting {
    key: "editor.shift_click_closes_tab",
    name: "Shift click closes a tab",
    description: "Middle click always does. Has no effect while tabs are off",
    default: true,
    control: Control::Toggle,
};

pub(crate) fn declare_settings(cx: &mut App) {
    let settings: [&'static dyn AnySetting; 3] = [&TABS, &PATH_ROW, &SHIFT_CLOSES];
    Settings::declare(Page::new(&editor::CATEGORY, "Tabs"), settings, cx);
}
