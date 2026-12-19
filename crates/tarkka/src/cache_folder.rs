//! The folder Tarkka keeps what it downloads or builds in, so it can be rebuilt when lost. Each
//! cache gets a folder in it, and the backends that fill them follow the setting as it changes.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{App, Global, SharedString};
use settings::{AnySetting, Category, Control, Folder, Page, Scope, Setting, Settings};

static CATEGORY: Category = Category::new("Storage", "Cache");

/// Unset, it's [`default`].
static FOLDER: Setting<Option<Folder>> = Setting {
    key: "cache.folder",
    name: "Cache folder",
    description: "Where Tarkka keeps what it can download again, such as language servers",
    default: None,
    control: Control::Folder {
        pick: Folder::picked,
        unset: |_, cx| {
            cx.try_global::<DefaultFolder>()
                .and_then(|folder| folder.0.clone())
                .unwrap_or_else(|| "Not set".into())
        },
    },
};

/// The folder used when the setting is unset, shown as its choice.
struct DefaultFolder(Option<SharedString>);

impl Global for DefaultFolder {}

/// `Tarkka` in the user's cache folder, as the environment names it.
pub fn default() -> Option<PathBuf> {
    let var = std::env::var_os;
    #[cfg(windows)]
    let cache = var("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let cache = var("HOME").map(|home| PathBuf::from(home).join("Library/Caches"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let cache = var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".cache")));
    cache.map(|cache| cache.join("Tarkka"))
}

/// Declares the setting, and points each cache at its folder in the one it names, from now on.
pub fn init(servers: Arc<lsp::LanguageServers>, cx: &mut App) {
    let default = default();
    cx.set_global(DefaultFolder(
        default
            .as_ref()
            .map(|folder| folder.display().to_string().into()),
    ));
    let settings: [&'static dyn AnySetting; 1] = [&FOLDER];
    Settings::declare(Page::new(&CATEGORY, "Cache"), settings, cx);
    let apply = move |cx: &mut App| {
        let folder = FOLDER
            .get_in(Scope::Everywhere, cx)
            .map(|folder| folder.path().to_path_buf())
            .or(default.clone());
        let servers_folder = folder.as_deref().map(language_servers);
        if servers.folder() != servers_folder {
            servers.set_folder(servers_folder);
        }
    };
    apply(cx);
    cx.observe_global::<Settings>(apply).detach();
}

/// Where language servers are installed.
fn language_servers(cache: &Path) -> PathBuf {
    cache.join("language-servers")
}

#[cfg(test)]
mod tests;
