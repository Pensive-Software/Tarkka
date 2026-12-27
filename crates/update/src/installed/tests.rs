use std::fs;

use model::Release;
use tempfile::TempDir;
use velopack::locator::VelopackLocatorConfig;

use super::*;
use crate::samples::serve;

/// A Tarkka at 0.1.0 installed in `folder`, with a server next to it that has `releases`.
fn installed(folder: &Path, releases: &[Release]) -> Installed {
    let root = folder.join("installed");
    let current = root.join("current");
    fs::create_dir_all(&current).unwrap();
    // Nothing here gets as far as running it.
    fs::write(root.join("Update.exe"), "").unwrap();
    let manifest = "<package><metadata><id>Tarkka</id><version>0.1.0</version>\
                    <mainExe>tarkka.exe</mainExe><channel>test</channel></metadata></package>";
    fs::write(current.join("sq.version"), manifest).unwrap();

    let server = serve(&folder.join("server"), releases);
    let packages = root.join("packages");
    let locator = VelopackLocatorConfig {
        UpdateExePath: root.join("Update.exe"),
        PackagesDir: packages.clone(),
        ManifestPath: current.join("sq.version"),
        CurrentBinaryDir: current,
        RootAppDir: root,
        IsPortable: true,
    };
    let velopack = UpdateManager::new(server, None, Some(locator));
    Installed::new(velopack.unwrap(), &packages)
}

model::updates_contract!(keeps_the_updates_contract, |check| {
    let folder = TempDir::new().unwrap();
    let served = std::cell::Cell::new(0);
    check(&|releases| {
        served.set(served.get() + 1);
        let folder = folder.path().join(served.get().to_string());
        Box::new(installed(&folder, releases))
    });
});

#[test]
fn a_package_that_isnt_the_one_listed_isnt_kept() {
    let folder = TempDir::new().unwrap();
    let release = Release {
        version: "0.2.0".into(),
        notes: String::new(),
    };
    let tarkka = installed(folder.path(), &[release]);
    tarkka.check().unwrap();
    let package = folder.path().join("server/Tarkka-0.2.0-full.nupkg");
    fs::write(package, "takkra").unwrap();
    tarkka.download("0.2.0", &|_| {}).unwrap_err();
    tarkka.install_on_exit("0.2.0").unwrap_err();
}

#[test]
fn it_knows_whether_another_tarkka_from_the_same_install_is_running() {
    let folder = TempDir::new().unwrap();
    let elsewhere = TempDir::new().unwrap();
    let tarkka = installed(folder.path(), &[]);
    let _other_install = installed(elsewhere.path(), &[]);
    assert!(!tarkka.running.another().unwrap());

    let second = installed(folder.path(), &[]);
    // Asking doesn't let go of its own place, so both still see each other.
    for _ in 0..2 {
        assert!(tarkka.running.another().unwrap());
        assert!(second.running.another().unwrap());
    }
    assert_eq!(tarkka.closes_another().unwrap(), cfg!(windows));

    drop(second);
    assert!(!tarkka.running.another().unwrap());
}

#[test]
fn a_build_nobody_installed_doesnt_update() {
    assert!(Installed::find().is_none());
}
