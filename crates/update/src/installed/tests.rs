use std::fs;

use tempfile::TempDir;
use velopack::{locator::VelopackLocatorConfig, sources::FileSource};

use super::*;

/// The package every release here has, and its hash.
const PACKAGE: &str = "tarkka";
const SHA256: &str = "99c1c26555d7b5b1e641ddd5bf21eb492aeebae226bd387bb0738e8cdae1513e";

/// A Tarkka at 0.1.0 installed in `folder`, with a server next to it that has `releases`.
fn installed(folder: &Path, releases: &[Release]) -> Installed {
    let root = folder.join("installed");
    let server = folder.join("server");
    let current = root.join("current");
    fs::create_dir_all(&current).unwrap();
    fs::create_dir_all(&server).unwrap();
    // Nothing here gets as far as running it.
    fs::write(root.join("Update.exe"), "").unwrap();
    let manifest = "<package><metadata><id>Tarkka</id><version>0.1.0</version>\
                    <mainExe>tarkka.exe</mainExe><channel>test</channel></metadata></package>";
    fs::write(current.join("sq.version"), manifest).unwrap();

    let packages = releases.iter().map(|release| {
        let name = format!("Tarkka-{}-full.nupkg", release.version);
        fs::write(server.join(&name), PACKAGE).unwrap();
        VelopackAsset {
            PackageId: "Tarkka".into(),
            Version: release.version.clone(),
            Type: "Full".into(),
            FileName: name,
            SHA256: SHA256.into(),
            Size: PACKAGE.len() as u64,
            NotesMarkdown: release.notes.clone(),
            ..VelopackAsset::default()
        }
    });
    let feed = VelopackAssetFeed {
        Assets: packages.collect(),
    };
    let feed = serde_json::to_string(&feed).unwrap();
    fs::write(server.join("releases.test.json"), feed).unwrap();

    let locator = VelopackLocatorConfig {
        UpdateExePath: root.join("Update.exe"),
        PackagesDir: root.join("packages"),
        ManifestPath: current.join("sq.version"),
        CurrentBinaryDir: current,
        RootAppDir: root,
        IsPortable: true,
    };
    let velopack = UpdateManager::new(FileSource::new(server), None, Some(locator));
    Installed::new(velopack.unwrap())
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
fn a_build_nobody_installed_doesnt_update() {
    assert!(Installed::find().is_none());
}
