//! How a dialog names the files whose edits it offers to save.

use std::path::PathBuf;

use gpui::SharedString;

pub(super) struct UnsavedFiles {
    /// "row.rs", or "2 files".
    which: String,
    /// The one file's path, or every file's name.
    pub subject: SharedString,
    /// Whose edits they are: "Its" or "Their".
    pub their: &'static str,
    /// "both" or "all 3", when there are several.
    pub all: Option<String>,
    /// The answer that saves them, such as "Save both".
    pub save: String,
}

impl UnsavedFiles {
    /// `None` when there are none.
    pub fn new(paths: &[PathBuf]) -> Option<Self> {
        let name = |path: &PathBuf| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            name.to_string_lossy().into_owned()
        };
        let all = match paths {
            [] => return None,
            [path] => {
                return Some(Self {
                    which: name(path),
                    subject: path.display().to_string().into(),
                    their: "Its",
                    all: None,
                    save: "Save".into(),
                });
            }
            [_, _] => "both".to_owned(),
            paths => format!("all {}", paths.len()),
        };
        let names: Vec<_> = paths.iter().map(name).collect();
        Some(Self {
            which: format!("{} files", paths.len()),
            subject: names.join(", ").into(),
            their: "Their",
            save: format!("Save {all}"),
            all: Some(all),
        })
    }

    /// Asks whether to save them before `doing` something, such as "closing".
    pub fn title(&self, doing: &str) -> String {
        format!("Save {} before {doing}?", self.which)
    }
}
