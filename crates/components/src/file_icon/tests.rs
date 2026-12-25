use super::*;

fn icon(name: &str, language: &str) -> IconName {
    for_file(name, language).0
}

#[test]
fn a_files_language_outranks_its_extension() {
    assert_eq!(icon("tool.rs", "python"), IconName::Python);
    assert_eq!(icon(".zshrc", "zsh"), IconName::FileTerminal);
    assert_eq!(
        icon("main.rs", "text"),
        IconName::File,
        "shown as plain text"
    );
}

#[test]
fn lock_and_git_files_keep_their_icons_whatever_their_language() {
    assert_eq!(icon("Cargo.lock", "toml"), IconName::FileLock);
    assert_eq!(icon(".gitconfig", "ini"), IconName::Git);
}
