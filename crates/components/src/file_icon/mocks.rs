use gpui::IntoElement as _;

use super::FileIcon;

const FILES: [&str; 16] = [
    "lib.rs",
    "Cargo.toml",
    "README.md",
    "package.json",
    "index.ts",
    "main.js",
    "setup.py",
    "main.go",
    ".gitignore",
    "shader.wgsl",
    "check.sh",
    "ci.yml",
    "logo.svg",
    "notes.txt",
    "Cargo.lock",
    "LICENSE",
];

pub(crate) fn mocks() -> Vec<mock::Mock> {
    vec![
        mock::Mock::component("file_icon", "gallery", || {
            let files = |style: fn(FileIcon) -> FileIcon| {
                FILES
                    .into_iter()
                    .chain(["check"])
                    .map(move |name| (name, style(FileIcon::file(name)).into_any_element()))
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
