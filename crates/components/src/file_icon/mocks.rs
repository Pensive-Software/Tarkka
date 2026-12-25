use gpui::IntoElement as _;

use super::FileIcon;

/// Each file, and the language it's highlighted as.
const FILES: [(&str, &str); 19] = [
    ("lib.rs", "rust"),
    ("Cargo.toml", "toml"),
    ("README.md", "markdown"),
    ("package.json", "json"),
    ("index.ts", "typescript"),
    ("main.js", "javascript"),
    ("setup.py", "python"),
    ("main.go", "go"),
    (".gitignore", "text"),
    ("shader.wgsl", "text"),
    ("check.sh", "bash"),
    ("ci.yml", "yaml"),
    ("logo.svg", "xml"),
    ("notes.txt", "text"),
    ("Cargo.lock", "toml"),
    ("LICENSE", "text"),
    (".zshrc", "zsh"),
    ("Dockerfile", "dockerfile"),
    ("check", "text"),
];

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("file_icon", "gallery", || {
            let files = |style: fn(FileIcon) -> FileIcon| {
                FILES.into_iter().map(move |(name, language)| {
                    (
                        name,
                        style(FileIcon::file(name, language)).into_any_element(),
                    )
                })
            };
            crate::Gallery::new("FileIcon")
                .section("Color", files(|icon| icon))
                .section("Mono", files(|icon| icon.mono(true)))
                .section("Dimmed", files(|icon| icon.dimmed(true)))
                .section(
                    "Folders",
                    [
                        ("Closed", FileIcon::folder(false).into_any_element()),
                        ("Open", FileIcon::folder(true).into_any_element()),
                        (
                            "Dimmed",
                            FileIcon::folder(false).dimmed(true).into_any_element(),
                        ),
                    ],
                )
                .into_any_element()
        })
        .size(960., 640.),
    ]
}
