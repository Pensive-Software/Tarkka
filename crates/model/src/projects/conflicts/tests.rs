use std::sync::Arc;

use gpui::TestAppContext;

use super::*;
use crate::fixtures::{self, CONFLICTED_SAMPLE, FakeGit, HARBOR_ROOT};

#[gpui::test]
async fn a_conflicts_sides_open_as_one_read_only_document(cx: &mut TestAppContext) {
    let projects = cx.new(|_| fixtures::trusting(Arc::new(FakeGit::default())));
    let (root, path) = (Path::new(HARBOR_ROOT), Path::new(CONFLICTED_SAMPLE));
    let open = projects.update(cx, |projects, cx| {
        projects.open_conflict_sides(root, path, cx)
    });
    let sides = open.await.unwrap().unwrap();
    sides.read_with(cx, |sides, _| {
        assert!(!sides.is_editable());
        let ours = sides.base_snapshot().rope().to_string();
        let theirs = sides.text().to_string();
        // Only their branch added the constant, and each has its own side of the conflicts.
        assert!(!ours.contains("MIN_FONT") && theirs.contains("pub const MIN_FONT"));
        assert!(ours.contains("* settings.ui_scale") && theirs.contains(".max(settings"));
        assert!(!ours.contains("<<<<<<<") && !theirs.contains("======="));
    });
    let clean = Path::new("src/gui/tooltip.rs");
    let open = projects.update(cx, |projects, cx| {
        projects.open_conflict_sides(root, clean, cx)
    });
    assert!(open.await.is_err());
}
