use super::*;

#[test]
fn a_folder_is_there_while_a_file_in_it_is_and_so_is_all_of_an_ignored_folder() {
    let files = WorktreeFiles {
        files: vec!["src/ui/menu.rs".into()],
        ignored_files: vec![".env".into()],
        ignored_folders: vec!["target".into()],
    };
    for there in ["src/ui/menu.rs", "src/ui", ".env", "target", "target/debug"] {
        assert!(files.has(Path::new(there)), "{there} isn't there");
    }
    assert!(files.lists(Path::new("target")));
    assert!(!files.lists(Path::new("target/debug")));
    for gone in ["src/ui/tab.rs", "src/u", "targets"] {
        assert!(!files.has(Path::new(gone)), "{gone} is there");
    }
}

#[test]
fn an_ignored_file_is_a_file_and_a_folder_isnt() {
    let files = WorktreeFiles {
        files: vec!["src/ui/menu.rs".into()],
        ignored_files: vec![".env".into()],
        ..WorktreeFiles::default()
    };
    for (path, is_file) in [("src/ui/menu.rs", true), (".env", true), ("src/ui", false)] {
        assert_eq!(files.has_file(Path::new(path)), is_file, "{path}");
    }
}
