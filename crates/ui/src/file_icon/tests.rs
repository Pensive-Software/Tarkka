use gpui::{AppContext as _, TestAppContext, div, prelude::*};
use model::fixtures;

use super::*;
use crate::test_support::init;

/// The icon each file is drawn with.
fn drawn(path: &'static str, cx: &mut TestAppContext) -> &'static str {
    let (_, cx) = cx.add_window_view(|_, cx| {
        let projects = cx.new(|_| fixtures::clean_projects());
        Shown(path, projects)
    });
    let icons = [
        "Go",
        "JavaScript",
        "Json",
        "Markdown",
        "Python",
        "Rust",
        "Toml",
        "TypeScript",
    ]
    .into_iter()
    .chain([
        "File",
        "FileCode",
        "FileCog",
        "FileImage",
        "FileTerminal",
        "FileText",
    ]);
    let selector = |icon: &str| -> &'static str { format!("file-icon:{icon}").leak() };
    icons
        .into_iter()
        .find(|icon| cx.debug_bounds(selector(icon)).is_some())
        .expect("an icon is drawn")
}

struct Shown(&'static str, Entity<Projects>);

impl Render for Shown {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        div().child(file_icon(Path::new(self.0), &self.1, cx))
    }
}

/// `components` names languages as the catalog in `language` does, with nothing but this to say
/// when one of them changes a name.
#[gpui::test]
fn each_language_with_an_icon_is_one_the_catalog_names(cx: &mut TestAppContext) {
    init(cx);
    for (path, icon) in [
        ("src/lib.rs", "Rust"),
        ("Cargo.toml", "Toml"),
        ("README.md", "Markdown"),
        ("package.json", "Json"),
        ("src/index.ts", "TypeScript"),
        ("src/app.tsx", "TypeScript"),
        ("main.js", "JavaScript"),
        ("setup.py", "Python"),
        ("main.go", "Go"),
        ("home/.bashrc", "FileTerminal"),
        ("run.bat", "FileTerminal"),
        ("run.fish", "FileTerminal"),
        ("run.ps1", "FileTerminal"),
        ("run.zsh", "FileTerminal"),
        ("setup.cfg", "FileCog"),
        ("ci.yml", "FileCog"),
        ("Dockerfile", "FileCode"),
        ("notes.txt", "FileText"),
        ("logo.png", "FileImage"),
    ] {
        assert_eq!(drawn(path, cx), icon, "{path}");
    }
}
