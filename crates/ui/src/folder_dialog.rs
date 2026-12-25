//! The system's dialog for picking one folder.

use std::path::PathBuf;

use gpui::{App, PathPromptOptions, Task};
use model::{Notice, Notices, Origin};

/// Asks for a folder, with the dialog's button saying `prompt`. Nothing comes back when the dialog
/// is dismissed, or fails, which is reported.
pub(crate) fn ask_for_folder(prompt: &'static str, cx: &mut App) -> Task<Option<PathBuf>> {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(prompt.into()),
    });
    cx.spawn(async move |cx| match picked.await {
        Ok(Ok(paths)) => paths.and_then(|paths| paths.into_iter().next()),
        Ok(Err(error)) => {
            let notice = Notice::failed("Couldn't ask for a folder", Origin::Ui, &error);
            cx.update(|cx| Notices::post(notice, cx));
            None
        }
        // The dialog went away without an answer.
        Err(_) => None,
    })
}
