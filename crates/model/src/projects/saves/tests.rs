use std::sync::Arc;

use gpui::{AppContext as _, TestAppContext};

use super::*;
use crate::{
    Earlier, GitBackend as _, Restore, Trust, Version,
    fixtures::{self, FakeGit},
};

/// A save that lands after would find the file changed, and leave the edits out of the stash.
#[gpui::test(iterations = 20)]
async fn a_stash_takes_the_edits_a_save_is_still_writing(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let path = PathBuf::from("crates/theme/src/colors.rs");
    let read = projects.update(cx, |projects, cx| projects.read_changes(root.clone(), cx));
    read.await.unwrap();
    let key = FileKey {
        source: Source::Uncommitted,
        path: path.clone(),
    };
    let open = projects.update(cx, |projects, cx| {
        projects.open_document(root.clone(), key, cx)
    });
    let document = open.await.document().unwrap().clone();
    document.update(cx, |document, cx| {
        document.edit(0..0, "// typed\n", cx);
        document.save(cx);
    });
    let stash = projects.update(cx, |projects, cx| projects.stash(&root, Vec::new(), cx));
    stash.await.unwrap();
    cx.run_until_parked();
    assert!(document.read_with(cx, |it, _| !it.is_dirty() && !it.has_conflict()));

    let stashes = git.changes(&root, Trust::Trusted, Earlier::up_to(0), None);
    let sha = stashes.unwrap().stashes[0].sha.clone();
    git.restore_stash(&root, Trust::Trusted, &sha, Restore::Pop)
        .unwrap();
    let Version::Text(popped) = git.read_file(&root, &path).unwrap() else {
        panic!("it isn't text");
    };
    assert!(popped.starts_with("// typed\n"));
}
