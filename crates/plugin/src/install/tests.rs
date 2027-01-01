use super::*;
use crate::tests::once_let_go;

fn fill(text: &'static str) -> impl FnMut(&Path, &Path) -> Result<()> {
    move |folder, _| Ok(fs::write(folder.join("file"), text)?)
}

fn filled(
    folder: &Path,
    stamp: &str,
    fill: impl FnMut(&Path, &Path) -> Result<()>,
) -> Result<Held> {
    let is_whole = |folder: &Path| folder.join("file").is_file();
    once_held(LOCK_WAIT, folder, stamp, is_whole, fill)
}

#[test]
fn a_folder_is_filled_once_for_each_stamp() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("a");
    let read = || fs::read_to_string(folder.join("file")).unwrap();
    drop(filled(&folder, "1", fill("one")).unwrap());
    drop(filled(&folder, "1", |_, _| panic!("it's there")).unwrap());
    assert_eq!(read(), "one");
    drop(filled(&folder, "2", fill("two")).unwrap());
    assert_eq!(read(), "two");
}

#[test]
fn a_folder_that_lost_a_file_is_filled_again() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("a");
    drop(filled(&folder, "1", fill("one")).unwrap());
    fs::remove_file(folder.join("file")).unwrap();
    drop(filled(&folder, "1", fill("again")).unwrap());
    assert_eq!(fs::read_to_string(folder.join("file")).unwrap(), "again");
}

#[test]
fn what_a_stopped_tarkka_left_is_removed_but_not_what_is_being_filled() {
    let parent = tempfile::tempdir().unwrap();
    let left = staging(&parent.path().join("a")).unwrap();
    let leave = || fs::create_dir_all(left.join("whole")).unwrap();
    leave();
    let check = |whole: &Path, _: &Path| {
        prune(parent.path(), &[]);
        assert!(whole.is_dir(), "it's being filled");
        Ok(fs::write(whole.join("file"), "x")?)
    };
    let holding = filled(&parent.path().join("a"), "1", check).unwrap();
    assert!(!left.exists());
    drop(holding);
    leave();
    once_let_go(|| {
        prune(parent.path(), &[]);
        !left.exists()
    });
}

#[test]
fn filling_that_fails_leaves_no_folder() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("a");
    let failed = once(
        &folder,
        "1",
        |_| true,
        |whole, _| {
            fs::write(whole.join("file"), "half")?;
            bail!("the disk is full")
        },
    );
    assert!(failed.is_err());
    let left: Vec<_> = fs::read_dir(parent.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, ["a.lock"]);
}

#[test]
fn pruning_leaves_what_is_held_or_kept() {
    let parent = tempfile::tempdir().unwrap();
    let at = |name: &str| parent.path().join(name);
    let held = filled(&at("held"), "1", fill("x")).unwrap();
    drop(filled(&at("kept"), "1", fill("x")).unwrap());
    drop(filled(&at("unused"), "1", fill("x")).unwrap());
    let prunes_to = |there: [bool; 3]| {
        once_let_go(|| {
            prune(parent.path(), &[at("kept")]);
            ["held", "kept", "unused"].map(|name| at(name).is_dir()) == there
        });
    };
    prunes_to([true, true, false]);
    drop(held);
    prunes_to([false, true, false]);
}
