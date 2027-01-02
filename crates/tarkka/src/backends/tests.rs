use std::{cell::Cell, fs};

use super::*;

#[test]
fn a_pull_requests_files_are_all_of_them_but_not_what_its_links_lead_to() {
    let folder = tempfile::tempdir().unwrap();
    let checkout = folder.path().join("0");
    for made in ["0/src", "other"] {
        fs::create_dir_all(folder.path().join(made)).unwrap();
    }
    for file in ["0/build.gradle", "0/src/Main.java", "other/secret"] {
        fs::write(folder.path().join(file), "").unwrap();
    }
    sandbox::link_folder(&checkout.join("link"), &folder.path().join("other")).unwrap();
    let mut files = files_below(&checkout).unwrap();
    files.sort();
    let expected = ["build.gradle", "link", "src/Main.java"].map(PathBuf::from);
    assert_eq!(files, expected);
}

#[test]
fn a_projects_files_are_those_of_its_submodules_but_not_of_what_its_links_lead_to() {
    let folder = tempfile::tempdir().unwrap();
    let worktree = folder.path().join("worktree");
    for made in ["worktree/.git", "worktree/module/.git", "other/.git"] {
        fs::create_dir_all(folder.path().join(made)).unwrap();
    }
    // Two that lead back to the worktree, each seen again in the other, and one out of it.
    for (link, target) in [("a", "worktree"), ("b", "worktree"), ("c", "other")] {
        sandbox::link_folder(&worktree.join(link), &folder.path().join(target)).unwrap();
    }
    let lists = Cell::new(0);
    let files = project_files(&worktree, |repository| {
        lists.set(lists.get() + 1);
        assert!(lists.get() < 10, "it goes round in circles");
        let names: &[&str] = if repository.ends_with("module") {
            &["In.java"]
        } else {
            &["a", "b", "c", "Main.java", "module"]
        };
        Ok(names.iter().map(PathBuf::from).collect())
    });
    let mut files = files.unwrap();
    files.sort();
    let expected = ["Main.java", "a", "b", "c", "module/In.java"].map(PathBuf::from);
    assert_eq!(files, expected);
    assert_eq!(lists.get(), 2);
}
