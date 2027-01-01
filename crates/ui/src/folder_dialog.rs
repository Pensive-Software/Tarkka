//! The system's dialog for picking files and folders.

use std::path::PathBuf;

use gpui::{App, PathPromptOptions, Task};
use model::{Notice, Notices, Origin};

/// Asks for a folder, with the dialog's button saying `prompt`. Nothing comes back when the dialog
/// is dismissed, or fails, which is reported.
pub(crate) fn ask_for_folder(prompt: &'static str, cx: &mut App) -> Task<Option<PathBuf>> {
    let picked = ask(true, false, prompt, cx);
    cx.spawn(async move |_| picked.await.into_iter().next())
}

/// Asks for any number of files, or of `folders`, as [`ask_for_folder`] does for one.
pub(crate) fn ask_for_paths(folders: bool, cx: &mut App) -> Task<Vec<PathBuf>> {
    ask(folders, true, "Add", cx)
}

fn ask(folders: bool, multiple: bool, prompt: &'static str, cx: &mut App) -> Task<Vec<PathBuf>> {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: !folders,
        directories: folders,
        multiple,
        prompt: Some(prompt.into()),
    });
    cx.spawn(async move |cx| match picked.await {
        Ok(Ok(paths)) => paths.unwrap_or_default(),
        Ok(Err(error)) => {
            let title = if folders {
                "Couldn't ask for a folder"
            } else {
                "Couldn't ask for a file"
            };
            let notice = Notice::failed(title, Origin::Ui, &error);
            cx.update(|cx| Notices::post(notice, cx));
            Vec::new()
        }
        // The dialog went away without an answer.
        Err(_) => Vec::new(),
    })
}
