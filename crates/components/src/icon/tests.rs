use gpui::AssetSource;

use super::*;

#[test]
fn every_icon_is_bundled() {
    for &name in IconName::VARIANTS {
        let file = assets::Assets.load(&name.path()).unwrap();
        assert!(file.is_some(), "{} is missing from assets", name.path());
    }
}
