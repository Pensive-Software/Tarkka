use super::*;
use crate::tests::once_let_go;

struct Machine {
    folder: tempfile::TempDir,
}

impl Machine {
    /// A home with a repository in it, whose worktree is `project`.
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("home/project/.git")).unwrap();
        fs::create_dir_all(folder.path().join("home/.ssh/keys")).unwrap();
        fs::create_dir_all(folder.path().join("libs/classes")).unwrap();
        fs::write(folder.path().join("libs/gson.jar"), "gson").unwrap();
        fs::create_dir(folder.path().join("home/.m2")).unwrap();
        fs::write(folder.path().join("home/.m2/settings.xml"), "").unwrap();
        Self { folder }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    fn text(&self, path: &str) -> String {
        self.at(path).to_str().unwrap().to_owned()
    }

    fn find(&self, given: &str) -> Result<Found, String> {
        find(
            given,
            &Places {
                worktree: &self.at("home/project"),
                home: Some(&self.at("home")),
                copies: None,
            },
        )
    }
}

#[test]
fn a_path_in_the_worktree_is_seen_there_even_before_it_is_made() {
    let machine = Machine::new();
    let inside = |path: &str| Ok(Found::InWorktree(path.to_owned()));
    assert_eq!(machine.find("libs/own.jar"), inside("libs/own.jar"));
    assert_eq!(machine.find("./libs/"), inside("libs"));
    let whole = machine.text("home/project/build/classes");
    assert_eq!(machine.find(&whole), inside("build/classes"));
}

#[test]
fn a_path_outside_the_worktree_is_a_file_or_a_folder() {
    let machine = Machine::new();
    let jar = machine.at("libs/gson.jar");
    let found = machine.find(jar.to_str().unwrap());
    assert_eq!(found, Ok(Found::File(jar)));
    let classes = machine.at("libs/classes");
    let found = machine.find(classes.to_str().unwrap());
    assert_eq!(found, Ok(Found::Folder(classes)));
    fs::create_dir(machine.at("home/jars")).unwrap();
    let found = machine.find("~/jars");
    assert_eq!(found, Ok(Found::Folder(machine.at("home").join("jars"))));
}

#[test]
fn what_must_not_be_lent_says_why() {
    let machine = Machine::new();
    for (path, why) in [
        ("../other".to_owned(), "isn't a path in the project"),
        (machine.text("libs/gone.jar"), "There's nothing at"),
        (machine.text("home"), "holds the home folder"),
        (machine.text("home/.ssh/keys"), "credentials are kept"),
        (
            machine.text("home/.m2/settings.xml"),
            "credentials are kept",
        ),
        (machine.text("libs/../home/.ssh"), "has a \"..\" in it"),
    ] {
        let refused = machine.find(&path).unwrap_err();
        assert!(refused.contains(why), "{path}: {refused}");
    }
}

/// Makes `link` lead to the folder `target`, as anyone may on Windows with a junction.
fn link(target: &Path, link: &Path) {
    sandbox::link_folder(link, target).unwrap();
}

#[test]
fn a_link_is_followed_unless_a_repository_has_it() {
    let machine = Machine::new();
    let classes = machine.at("libs/classes");
    link(&classes, &machine.at("current"));
    let found = machine.find(&machine.text("current"));
    assert_eq!(found, Ok(Found::Folder(machine.at("current"))));

    fs::create_dir_all(machine.at("other/.git")).unwrap();
    link(&classes, &machine.at("other/classes"));
    // Through a link of the user's own to one the repository has, too.
    link(&machine.at("other/classes"), &machine.at("latest"));
    for path in ["other/classes", "latest"].map(|path| machine.text(path)) {
        for path in [format!("{path}/"), path] {
            let refused = machine.find(&path).unwrap_err();
            assert!(refused.contains("a link in a repository"), "{refused}");
        }
    }
}

#[test]
fn a_file_is_copied_again_only_once_it_changes() {
    let machine = Machine::new();
    let (jar, copies) = (machine.at("libs/gson.jar"), machine.at("copies"));
    let copied = || copy(&jar, "gson.jar", Some(&copies)).unwrap();
    let (first, _held) = copied();
    assert_eq!(fs::read_to_string(first.join("gson.jar")).unwrap(), "gson");
    assert_eq!(copied().0, first);
    fs::write(&jar, "newer gson").unwrap();
    let (second, held) = copied();
    assert_ne!(first, second);
    // One no server has any more is removed.
    drop(held);
    once_let_go(|| {
        install::prune(&copies, &[]);
        !second.is_dir()
    });
    assert!(first.is_dir());
}
