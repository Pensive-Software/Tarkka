//! The Plugins category in Settings: a page for each plugin that reads folders outside the
//! worktree, such as the JDKs installed, with a switch for each kind it reads. They're about this
//! machine, not a project, so every project follows the same ones.
//!
//! The settings are made from the plugins the backend found, once, so they live as long as the
//! app. Finding the folders of each kind reads the disk, so that's done off the main thread, and
//! the pages are listed once it's done.

use std::sync::Arc;

use gpui::{App, Global};
use model::{FoldersOff, LanguageServerBackend, PluginFolder, PluginSummary};
use settings::{AnySetting, Category, Choice, Control, Page, Scope, Setting, Settings};

use crate::languages::{forever, leak};

pub(crate) static CATEGORY: Category =
    Category::new("Plugins", "What the plugins installed may read").everywhere_only();

/// The settings made for the backend's plugins, and the backend they turn folders off in.
struct PluginSettings {
    folders: Vec<FolderSetting>,
    backend: Arc<dyn LanguageServerBackend>,
    /// What the backend was last told is off.
    told: Option<FoldersOff>,
}

impl Global for PluginSettings {}

/// Whether a plugin may read one kind of folder.
struct FolderSetting {
    plugin: String,
    kind: String,
    on: &'static Setting<bool>,
}

/// Lists a page in Plugins for each plugin `backend` found that reads folders outside the
/// worktree, and turns each kind off in it as its setting says, from now on, once it has found
/// the folders. Without such a plugin, Settings lists no Plugins at all. Declaring them again
/// keeps the ones already made.
pub fn declare_settings(backend: Arc<dyn LanguageServerBackend>, cx: &mut App) {
    if cx.has_global::<PluginSettings>() {
        return;
    }
    let listing = backend.clone();
    let found = cx
        .background_executor()
        .spawn(async move { listing.plugins() });
    cx.spawn(async move |cx| {
        let plugins = found.await;
        cx.update(|cx| declare_found(backend, plugins, cx));
    })
    .detach();
}

/// [`declare_settings`] for `plugins`, which `backend` found.
pub(crate) fn declare_found(
    backend: Arc<dyn LanguageServerBackend>,
    plugins: Vec<PluginSummary>,
    cx: &mut App,
) {
    if cx.has_global::<PluginSettings>() {
        return;
    }
    let mut folders = Vec::new();
    for plugin in plugins {
        if plugin.folders.is_empty() {
            continue;
        }
        let page = Page::new(&CATEGORY, leak(plugin.name.clone())).card(leak(format!(
            "Version {}: folders outside the project it reads",
            plugin.version
        )));
        let mut listed: Vec<&'static dyn AnySetting> = Vec::new();
        for folder in &plugin.folders {
            let on = folder_setting(&plugin, folder);
            listed.push(on);
            folders.push(FolderSetting {
                plugin: plugin.id.clone(),
                kind: folder.kind.clone(),
                on,
            });
        }
        Settings::declare(page, listed, cx);
    }
    cx.set_global(PluginSettings {
        folders,
        backend,
        told: None,
    });
    apply(cx);
    cx.observe_global::<Settings>(apply).detach();
}

/// Whether `plugin` may read the folders of `folder`'s kind, which lists them.
fn folder_setting(plugin: &PluginSummary, folder: &PluginFolder) -> &'static Setting<bool> {
    let found: Vec<_> = (folder.found.iter())
        .map(|path| path.display().to_string())
        .collect();
    let reads = match found.as_slice() {
        [] => "There are none on this machine".to_owned(),
        [one] => format!("It reads {one}"),
        many => format!("It reads {} of them: {}", many.len(), many.join(", ")),
    };
    forever(Setting {
        key: leak(format!("plugins.{}.folders.{}", plugin.id, folder.kind)),
        name: leak(folder.label.clone()),
        description: leak(format!("{}. {reads}", folder.why.trim_end_matches('.'))),
        default: true,
        control: Control::Switch(|_, _| {
            [
                Choice::new(false, "Off").note("Servers that start from now on can't read them"),
                Choice::new(true, "On"),
            ]
        }),
    })
}

/// Tells the backend which kinds are off, when that changed.
fn apply(cx: &mut App) {
    let Some(made) = cx.try_global::<PluginSettings>() else {
        return;
    };
    let off: FoldersOff = (made.folders.iter())
        .filter(|folder| !folder.on.get_in(Scope::Everywhere, cx))
        .map(|folder| (folder.plugin.clone(), folder.kind.clone()))
        .collect();
    if made.told.as_ref() == Some(&off) {
        return;
    }
    made.backend.set_plugin_folders_off(off.clone());
    cx.global_mut::<PluginSettings>().told = Some(off);
}

#[cfg(any(test, feature = "mocks"))]
mod sample;
#[cfg(any(test, feature = "mocks"))]
pub(crate) use sample::SamplePlugins;

#[cfg(test)]
mod tests;
