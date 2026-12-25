//! The icon before a file or folder in a tree: a language's logo or a Lucide icon for the kind of
//! file, in its kind's color or in the arrows' color.

use std::path::Path;

use gpui::{
    App, InteractiveElement as _, IntoElement, ParentElement, RenderOnce, Styled, Window, div,
};
use theme::{ActiveTheme, ColorRole, dp};

use crate::{Icon, IconName, ListRow};

#[derive(Clone, IntoElement)]
pub struct FileIcon {
    icon: IconName,
    color: ColorRole,
    mono: bool,
    dimmed: bool,
}

impl FileIcon {
    /// The icon for the file called `name`, which is highlighted as `language`, in its kind's
    /// color.
    pub fn file(name: &str, language: &str) -> Self {
        let (icon, color) = for_file(name, language);
        Self {
            icon,
            color,
            mono: false,
            dimmed: false,
        }
    }

    pub fn folder(open: bool) -> Self {
        Self {
            icon: if open {
                IconName::FolderOpen
            } else {
                IconName::Folder
            },
            color: |colors| colors.text_faint,
            mono: false,
            dimmed: false,
        }
    }

    /// In `text_faint`, the arrows' color, whatever the kind.
    pub fn mono(mut self, mono: bool) -> Self {
        self.mono = mono;
        self
    }

    /// In `text_disabled`, for what `.gitignore` leaves out.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }
}

/// The icon for the file called `name` in `language`, and its kind's color. The colors borrow
/// syntax roles until themes have roles of their own for icons.
fn for_file(name: &str, language: &str) -> (IconName, ColorRole) {
    let name = name.to_lowercase();
    if name.starts_with("license") {
        return (IconName::ScrollText, |colors| colors.text_faint);
    }
    if name.starts_with(".git") {
        return (IconName::Git, |colors| colors.syntax.tag);
    }
    let extension = Path::new(&name)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    match extension {
        "lock" => return (IconName::FileLock, |colors| colors.text_faint),
        // It's highlighted as XML, but it's a picture to whoever is looking for it.
        "svg" => return for_kind(extension),
        _ => {}
    }
    match language {
        "rust" => (IconName::Rust, |colors| colors.syntax.number),
        "toml" => (IconName::Toml, |colors| colors.syntax.keyword),
        "markdown" => (IconName::Markdown, |colors| colors.syntax.function),
        "json" => (IconName::Json, |colors| colors.syntax.r#type),
        "typescript" | "tsx" => (IconName::TypeScript, |colors| colors.syntax.function),
        "javascript" => (IconName::JavaScript, |colors| colors.syntax.r#type),
        "python" => (IconName::Python, |colors| colors.syntax.keyword),
        "go" => (IconName::Go, |colors| colors.syntax.operator),
        "bash" | "batch" | "fish" | "powershell" | "zsh" => {
            (IconName::FileTerminal, |colors| colors.syntax.string)
        }
        "ini" | "yaml" => (IconName::FileCog, |colors| colors.syntax.keyword),
        // A file in no language `language` knows is plain text to it.
        "text" => for_kind(extension),
        _ => (IconName::FileCode, |colors| colors.syntax.number),
    }
}

/// The icon for a file that isn't in a language, by its extension.
fn for_kind(extension: &str) -> (IconName, ColorRole) {
    match extension {
        "json5" => (IconName::Json, |colors| colors.syntax.r#type),
        "pyi" => (IconName::Python, |colors| colors.syntax.keyword),
        "wgsl" => (IconName::FileCode, |colors| colors.syntax.number),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "bmp" => {
            (IconName::FileImage, |colors| colors.syntax.operator)
        }
        "txt" => (IconName::FileText, |colors| colors.syntax.function),
        _ => (IconName::File, |colors| colors.text_faint),
    }
}

impl RenderOnce for FileIcon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = &cx.theme().colors;
        let color = if self.dimmed {
            colors.text_disabled
        } else if self.mono {
            colors.text_faint
        } else {
            (self.color)(colors)
        };
        let size = ListRow::mark(cx.density());
        let drawn = if self.icon.is_logo() {
            size - dp(2.)
        } else {
            size
        };
        let icon = self.icon;
        div()
            .debug_selector(move || format!("file-icon:{icon:?}"))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size)
            .child(Icon::new(self.icon).exact_size(drawn).color(color))
    }
}

#[cfg(test)]
mod tests;

#[cfg(feature = "mocks")]
mod mocks;
#[cfg(feature = "mocks")]
pub(crate) use mocks::mocks;
