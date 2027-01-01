//! Views: the screens and panels that read models and own their view state.

mod age;
mod blame;
mod changed_files;
mod control_notice;
#[cfg(feature = "mocks")]
mod demo_window;
mod description;
mod editor;
mod file_icon;
mod focus_back;
mod folder_dialog;
mod fuzzy;
mod grouped;
mod images;
mod list_splice;
#[cfg(feature = "mocks")]
mod mock_browser;
#[cfg(feature = "mocks")]
mod mock_window;
mod notices;
mod palette;
mod people;
mod picture;
mod plugins;
mod popover;
mod project;
mod projects_folder;
mod pull_request_icon;
mod pull_requests;
mod rail_gear;
mod read_error;
mod reading;
mod review_mark;
mod root;
mod run_configs;
mod search_field;
mod searched;
mod setting_control;
mod settings;
mod shortcut;
mod sign_in;
mod slide;
mod slow_load;
mod syntax_role;
mod terminal;
#[cfg(test)]
mod test_support;
mod text_editing;
mod text_input;
mod ticking;
mod tree;
mod updates;
mod while_drawn;
mod window_corner;
mod window_frame;
mod written;

use std::{rc::Rc, time::Duration};

use ::settings::Category;
use gpui::{Action, App, Context, KeyBinding, KeyBindingContextPredicate, Task, Window};
use theme::{Dp, dp};

#[cfg(feature = "mocks")]
pub use demo_window::open_demo_window;
#[cfg(feature = "mocks")]
pub use mock_browser::MockThumbnails;
pub use palette::{Keyword, NewRepository, PaletteEvent, PaletteView, Tab};
pub use plugins::{
    apply as apply_language_servers, declare_settings as declare_plugin_settings,
    follow_language_servers, refresh_plugins, start_plugins,
};
pub use project::{base_branch::follow_base_branches, merge_commits::follow_merge_commits};
pub use root::{Tarkka, open_window, save_on_quit};
pub use terminal::options::declare_settings as declare_terminal_settings;
pub use updates::{check_for_updates, declare_settings as declare_update_settings};

/// The width of a view's panel beside the rail. Every view uses it, so switching between them reads
/// as a change of view rather than a new place.
const PANEL: Dp = dp(280.);

pub(crate) static GIT: Category = Category::new("Git", "Branches, worktrees and repositories");

pub fn init(cx: &mut App) {
    people::init(cx);
    declare_settings(cx);
    bind_keys(cx);
}

/// The shortcut labels are read from these bindings too.
fn bind_keys(cx: &mut App) {
    text_editing::bind_keys(cx);
    text_input::bind_keys(cx);
    editor::bind_keys(cx);
    palette::bind_keys(cx);
    popover::bind_keys(cx);
    project::bind_keys(cx);
    pull_requests::bind_keys(cx);
    reading::bind_keys(cx);
    root::bind_keys(cx);
    run_configs::bind_keys(cx);
    settings::bind_keys(cx);
    terminal::bind_keys(cx);
    #[cfg(feature = "mocks")]
    mock_browser::bind_keys(cx);
}

/// The palette and the settings view list what's declared here. Declaring settings again lists each
/// once.
fn declare_settings(cx: &mut App) {
    palette::declare_settings(cx);
    notices::declare_settings(cx);
    editor::declare_settings(cx);
    editor::declare_conflict_settings(cx);
    editor::declare_wrap_settings(cx);
    project::files_options::declare_settings(cx);
    project::tab_options::declare_settings(cx);
    project::base_branch::declare_settings(cx);
    project::merge_commits::declare_settings(cx);
    changed_files::layout::declare_settings(cx);
    project::worktree_folder::declare_settings(cx);
    projects_folder::declare_settings(cx);
    project::background_fetch::declare_settings(cx);
    pull_requests::declare_settings(cx);
    run_configs::declare_settings(cx);
    components::declare_scroll_settings(cx);
}

/// Reads `secondary-` as Cmd on macOS and Ctrl elsewhere, unlike `KeyBinding::new`.
fn key_binding(keys: &str, action: impl Action, context: Option<&str>, cx: &App) -> KeyBinding {
    let context = context.map(|context| {
        Rc::new(KeyBindingContextPredicate::parse(context).expect("the key context is valid"))
    });
    KeyBinding::load(keys, Box::new(action), context, false, None, cx)
        .expect("the keystrokes are valid")
}

/// Whether what's beside the panels has little room to spare.
fn is_narrow(window: &Window) -> bool {
    Dp::from_pixels(window.viewport_size().width, window.rem_size()) < dp(500.)
}

/// For a component's event that carries no value, such as a click.
fn view_callback<V: 'static>(
    cx: &Context<V>,
    handler: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = cx.entity().downgrade();
    move |window, cx| {
        view.update(cx, |view, cx| handler(view, window, cx)).ok();
    }
}

/// For events that carry a value, such as a selected index.
fn view_callback_with<V: 'static, T: 'static>(
    cx: &Context<V>,
    handler: impl Fn(&mut V, T, &mut Window, &mut Context<V>) + 'static,
) -> impl Fn(T, &mut Window, &mut App) + 'static {
    let view = cx.entity().downgrade();
    move |value, window, cx| {
        view.update(cx, |view, cx| handler(view, value, window, cx))
            .ok();
    }
}

/// Dropping the task cancels it.
fn change_after<V: 'static>(
    duration: Duration,
    change: impl FnOnce(&mut V) + 'static,
    cx: &mut Context<V>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(duration).await;
        this.update(cx, |this, cx| {
            change(this);
            cx.notify();
        })
        .ok();
    })
}

#[cfg(feature = "mocks")]
pub fn mocks() -> Vec<mock::Mock> {
    [
        root::mocks(),
        palette::mocks(),
        project::mocks(),
        pull_requests::mocks(),
        editor::mocks::mocks(),
        reading::mocks::mocks(),
        settings::mocks(),
        terminal::mocks::mocks(),
        notices::mocks(),
        mock_browser::mocks(),
    ]
    .into_iter()
    .flatten()
    // A headless render starts without the app's keys, and labels name only bound keys.
    .map(|mock| mock.with_setup(bind_keys))
    .collect()
}

#[cfg(feature = "mocks")]
pub fn every_mock() -> Vec<mock::Mock> {
    components::mocks().into_iter().chain(mocks()).collect()
}
