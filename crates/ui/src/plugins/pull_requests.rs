//! Whether a project's pull requests are analyzed in a sandbox. Only a project has the setting, as
//! trusting everyone who can open a pull request says something about one repository.

use gpui::App;
use settings::{AnySetting, Choice, Control, Page, Scope, Setting, Settings};

static SANDBOX: Setting<bool> = Setting {
    key: "sandbox_pull_requests",
    name: "Sandbox language servers",
    description: "Keeps code that analyzing one runs, such as build scripts, from your other files",
    default: true,
    control: Control::Switch(|_, _| {
        [
            Choice::new(false, "Off").warning(
                "Opening a pull request can run its author's code with access to all your files. \
                 Only turn this off if you trust everyone who can open one",
            ),
            Choice::new(true, "On"),
        ]
    }),
};

pub(super) fn declare_settings(cx: &mut App) {
    let page = Page::new(&crate::GIT, "Pull requests");
    Settings::declare_per_project(page, [&SANDBOX as &dyn AnySetting], cx);
}

/// Whether the user trusts everyone who can open a pull request in the project `scope` is for.
pub(super) fn trusted(scope: Scope, cx: &App) -> bool {
    !SANDBOX.get_in(scope, cx)
}
