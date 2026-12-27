//! A folder of releases to update from, as the server has them.

use std::{fs, path::Path};

use model::Release;
use velopack::{VelopackAsset, VelopackAssetFeed, sources::FileSource};

/// The package every release here has, and its hash.
const PACKAGE: &str = "tarkka";
const SHA256: &str = "99c1c26555d7b5b1e641ddd5bf21eb492aeebae226bd387bb0738e8cdae1513e";

/// Writes `releases` to `folder`, for the channel `test`.
pub fn serve(folder: &Path, releases: &[Release]) -> FileSource {
    fs::create_dir_all(folder).unwrap();
    let packages = releases.iter().map(|release| {
        let name = format!("Tarkka-{}-full.nupkg", release.version);
        fs::write(folder.join(&name), PACKAGE).unwrap();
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
    fs::write(folder.join("releases.test.json"), feed).unwrap();
    FileSource::new(folder)
}
