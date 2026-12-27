use model::Release;
use tempfile::TempDir;

use super::*;
use crate::samples::serve;

/// The Tarkka a package installed in `root`, whose server has `releases`.
fn packaged(root: &Path, release: &str, releases: &[Release]) -> Option<Packaged> {
    let (bin, share) = (root.join("usr/bin"), root.join("usr/share/tarkka"));
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&share).unwrap();
    fs::write(share.join("release"), release).unwrap();
    let server = serve(&root.join("server"), releases);
    Packaged::within(&bin, Box::new(server))
}

fn release(version: &str) -> Release {
    Release {
        version: version.into(),
        notes: format!("What {version} changed"),
    }
}

#[test]
fn it_finds_the_newest_and_the_page_to_get_it_from() {
    let root = TempDir::new().unwrap();
    let releases = ["0.1.0", "0.2.0", "0.10.0"].map(release);
    let tarkka = packaged(root.path(), "test 0.1.0\n", &releases).unwrap();
    let found = tarkka.check().unwrap().unwrap();
    assert_eq!(found.version, "0.10.0");
    assert_eq!(found.releases, ["0.10.0", "0.2.0"].map(release));
    let page = found.page.unwrap();
    assert!(
        page.starts_with(SERVER) && page.ends_with("/download"),
        "{page}"
    );
}

#[test]
fn it_finds_nothing_when_its_the_newest() {
    let root = TempDir::new().unwrap();
    let tarkka = packaged(root.path(), "test 0.2.0", &[release("0.2.0")]).unwrap();
    assert_eq!(tarkka.check().unwrap(), None);
}

#[test]
fn only_a_tarkka_from_a_package_is_one() {
    let root = TempDir::new().unwrap();
    let server = serve(&root.path().join("server"), &[]);
    assert!(Packaged::within(root.path(), Box::new(server)).is_none());
    assert!(Packaged::find().is_none());
}
