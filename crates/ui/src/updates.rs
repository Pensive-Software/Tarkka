//! Looking for updates to Tarkka as it runs, and the setting that stops that.

use std::time::Duration;

use gpui::App;
use model::Updates;
use settings::{AnySetting, Category, Control, Page, Scope, Setting, Settings};

pub(crate) static CATEGORY: Category = Category::new("Updates", "New versions of Tarkka");

static CHECK: Setting<bool> = Setting {
    key: "updates.check",
    name: "Check for updates",
    description: "When Tarkka starts and every four hours after that. An Update button shows in \
                  the title bar when there's a new version, and nothing downloads until you \
                  click it",
    default: true,
    control: Control::Toggle,
};

/// Leaves the launch alone, and gives the settings file time to turn this off.
const FIRST: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(4 * 60 * 60);

/// Declares the Updates settings, for a Tarkka that can update itself.
pub fn declare_settings(cx: &mut App) {
    let checking: [&'static dyn AnySetting; 1] = [&CHECK];
    Settings::declare(Page::new(&CATEGORY, "Checking"), checking, cx);
}

/// Looks for updates from now on, while the setting says to.
pub fn check_for_updates(cx: &mut App) {
    let Some(updates) = Updates::try_global(cx) else {
        return;
    };
    cx.spawn(async move |cx| {
        let mut wait = FIRST;
        loop {
            cx.background_executor().timer(wait).await;
            wait = EVERY;
            cx.update(|cx| {
                if CHECK.get_in(Scope::Everywhere, cx) {
                    updates.update(cx, |updates, cx| updates.check(cx));
                }
            });
        }
    })
    .detach();
}
