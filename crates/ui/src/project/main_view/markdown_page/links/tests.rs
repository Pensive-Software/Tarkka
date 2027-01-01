use super::*;

#[test]
fn a_link_goes_from_its_files_folder_or_from_the_root() {
    let file = |path: &str| Target::File(path.into());
    for (address, goes) in [
        ("design.md", file("docs/design.md")),
        ("./a/../my%20notes.md?raw=1#top", file("docs/my notes.md")),
        ("../LICENSE", file("LICENSE")),
        ("/README.md", file("README.md")),
        ("../../ferry/a.md", file("../ferry/a.md")),
        ("../../../a.md", file("../../a.md")),
        ("/../a.md", file("../a.md")),
        ("%2e%2e/%2e%2e/a.md", file("../a.md")),
        ("#the%20end", Target::Heading("the end".into())),
        ("mailto:crew@harbor.example", Target::Page),
        ("https://harbor.example/a.md#top", Target::Page),
    ] {
        assert_eq!(
            target(Path::new("docs/guide.md"), address),
            goes,
            "{address}"
        );
    }
}

#[test]
fn a_heading_is_found_by_the_name_github_gives_it() {
    let text = "# What's `new`?\n\ntext\n\n## Build it\n\n## Build it\n\n## Über_uns\n\n## ⚙️ Setup\n\n## हिन्दी\n";
    let blocks = markdown::Document::file(text).blocks;
    for (name, at) in [
        ("whats-new", Some(0)),
        ("build-it", Some(2)),
        ("build-it-1", Some(3)),
        ("über_uns", Some(4)),
        ("\u{fe0f}-setup", Some(5)),
        ("हिन्दी", Some(6)),
        ("build-it-2", None),
        ("text", None),
    ] {
        assert_eq!(heading(&blocks, name), at, "{name}");
    }
}
