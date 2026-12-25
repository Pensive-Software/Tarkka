use std::sync::Arc;

use gpui::TestAppContext;

use super::*;
use crate::fixtures::{self, CONFLICTED_SAMPLE, FakeGit, HARBOR_ROOT};

#[gpui::test]
async fn a_conflict_opens_read_only_as_each_side_and_their_base_have_it(cx: &mut TestAppContext) {
    let projects = cx.new(|_| fixtures::trusting(Arc::new(FakeGit::default())));
    let (root, path) = (Path::new(HARBOR_ROOT), Path::new(CONFLICTED_SAMPLE));
    let open = projects.update(cx, |projects, cx| {
        projects.open_conflict_sides(root, path, cx)
    });
    let opened = open.await.unwrap().documents().unwrap();
    opened.sides.read_with(cx, |sides, _| {
        assert!(!sides.is_editable());
        let ours = sides.base_snapshot().rope().to_string();
        let theirs = sides.text().to_string();
        // Only their branch added the constant, and each has its own side of the conflicts.
        assert!(!ours.contains("MIN_FONT") && theirs.contains("pub const MIN_FONT"));
        assert!(ours.contains("* settings.ui_scale") && theirs.contains(".max(settings"));
        assert!(!ours.contains("<<<<<<<") && !theirs.contains("======="));
    });
    opened.base.unwrap().read_with(cx, |base, _| {
        assert!(!base.is_editable());
        let base = base.text().to_string();
        assert!(!base.contains("MIN_FONT") && !base.contains("settings.ui_scale"));
    });
    let clean = Path::new("src/gui/tooltip.rs");
    let open = projects.update(cx, |projects, cx| {
        projects.open_conflict_sides(root, clean, cx)
    });
    assert!(open.await.is_err());
}
