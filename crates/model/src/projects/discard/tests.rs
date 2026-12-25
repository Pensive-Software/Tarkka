use std::{sync::Arc, time::Duration};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    Earlier, GitBackend as _, Trust, Version,
    fixtures::{self, FakeGit},
};

const COLORS: &str = "crates/theme/src/colors.rs";

struct Sample {
    git: Arc<FakeGit>,
    projects: Entity<Projects>,
    root: PathBuf,
}

impl Sample {
    async fn read(cx: &mut TestAppContext) -> Self {
        let git = Arc::new(FakeGit::default());
        let projects = cx.new(|_| fixtures::trusting(git.clone()));
        let root = PathBuf::from(fixtures::TARKKA_ROOT);
        projects
            .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
            .await
            .unwrap();
        Self {
            git,
            projects,
            root,
        }
    }

    async fn discard(&self, path: &str, cx: &mut TestAppContext) -> SharedString {
        let discard = self.projects.update(cx, |projects, cx| {
            projects.discard(&self.root, &[path.into()], cx)
        });
        discard.await.unwrap();
        self.projects.read_with(cx, |projects, cx| {
            let state = projects.read_worktree(&self.root, cx).unwrap();
            state.discarded().last().unwrap().sha.clone()
        })
    }

    /// What the changes say of the file at `path`, or none when it has no change.
    fn file(
        &self,
        path: &str,
        cx: &mut TestAppContext,
    ) -> Option<(Option<FileStatus>, Option<FileStatus>, usize, usize)> {
        self.projects.read_with(cx, |projects, cx| {
            let changes = projects.changes(&self.root, cx).unwrap();
            let file = changes.file(Path::new(path))?;
            Some((file.index, file.worktree, file.added, file.removed))
        })
    }

    fn on_disk(&self, path: &str) -> Version {
        self.git.read_file(&self.root, Path::new(path)).unwrap()
    }

    /// The stashes Git has, and those the changes list.
    fn stashes(&self, cx: &mut TestAppContext) -> (usize, usize) {
        let git = self
            .git
            .changes(&self.root, Trust::Trusted, Earlier::up_to(0), None);
        let listed = self.projects.read_with(cx, |projects, cx| {
            projects.changes(&self.root, cx).unwrap().stashes.len()
        });
        (git.unwrap().stashes.len(), listed)
    }

    fn pending(&self, cx: &mut TestAppContext) -> usize {
        self.projects.read_with(cx, |projects, cx| {
            let state = projects.read_worktree(&self.root, cx).unwrap();
            state.discarded().count()
        })
    }
}

#[gpui::test]
async fn a_discarded_file_is_as_committed_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let before = sample.file(COLORS, cx).unwrap();
    let (changed, stashes) = (sample.on_disk(COLORS), sample.stashes(cx));

    let sha = sample.discard(COLORS, cx).await;
    assert_eq!(sample.file(COLORS, cx), None);
    assert_ne!(sample.on_disk(COLORS), changed);
    let discarded = sample.projects.read_with(cx, |projects, cx| {
        let state = projects.read_worktree(&sample.root, cx).unwrap();
        state.discarded().next().cloned().unwrap()
    });
    assert_eq!(discarded.paths, [PathBuf::from(COLORS)]);
    assert!(!discarded.deleted);
    // Git keeps it in a stash, which the changes leave out while Undo is offered.
    assert_eq!(sample.stashes(cx), (stashes.0 + 1, stashes.1));

    let undo = sample.projects.update(cx, |projects, cx| {
        projects.undo_discard(&sample.root, &sha, cx)
    });
    undo.await.unwrap();
    assert_eq!(sample.file(COLORS, cx), Some(before));
    assert_eq!(sample.on_disk(COLORS), changed);
    assert_eq!(sample.stashes(cx), stashes);
    assert_eq!(sample.pending(cx), 0);
}

#[gpui::test]
async fn a_discard_ends_once_undo_for_passes_unless_its_held(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let stashes = sample.stashes(cx);
    let sha = sample.discard(COLORS, cx).await;
    let hold = |held: bool, cx: &mut TestAppContext| {
        sample.projects.update(cx, |projects, cx| {
            projects.hold_discarded(&sample.root, &sha, held, cx)
        })
    };
    let wait = |time: Duration, cx: &mut TestAppContext| {
        cx.executor().advance_clock(time);
        cx.run_until_parked();
    };
    let second = Duration::from_secs(1);

    wait(UNDO_FOR - second, cx);
    assert_eq!(sample.pending(cx), 1);
    hold(true, cx);
    wait(UNDO_FOR * 8, cx);
    assert_eq!(sample.pending(cx), 1, "it ended while held");
    hold(false, cx);
    wait(UNDO_FOR - second, cx);
    assert_eq!(
        sample.pending(cx),
        1,
        "letting go didn't start its time over"
    );
    wait(second, cx);
    assert_eq!(sample.pending(cx), 0);
    assert_eq!(sample.stashes(cx), stashes, "its stash wasn't dropped");
    assert_eq!(sample.file(COLORS, cx), None);
}

#[gpui::test]
async fn a_file_no_commit_has_is_deleted_and_comes_back_staged(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let path = "crates/components/src/palette/row.rs";
    let before = sample.file(path, cx).unwrap();
    assert_eq!(before.0, Some(FileStatus::Added), "it isn't staged");

    let sha = sample.discard(path, cx).await;
    assert_eq!(sample.on_disk(path), Version::Missing);
    let deleted = sample.projects.read_with(cx, |projects, cx| {
        let state = projects.read_worktree(&sample.root, cx).unwrap();
        state.discarded().next().unwrap().deleted
    });
    assert!(deleted);

    let undo = sample.projects.update(cx, |projects, cx| {
        projects.undo_discard(&sample.root, &sha, cx)
    });
    undo.await.unwrap();
    assert_eq!(sample.file(path, cx), Some(before));
}

#[gpui::test]
async fn a_staged_deletion_is_discarded_and_comes_back_staged(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let deleted = sample.projects.read_with(cx, |projects, cx| {
        let changes = projects.changes(&sample.root, cx).unwrap();
        let mut files = changes.uncommitted.iter();
        let deleted = files.find(|file| file.status() == FileStatus::Deleted);
        deleted.unwrap().path.clone()
    });
    let path = deleted.to_str().unwrap();
    sample.projects.update(cx, |projects, cx| {
        projects
            .set_staged(&sample.root, &deleted, true, cx)
            .detach()
    });
    cx.run_until_parked();
    let before = sample.file(path, cx).unwrap();
    assert_eq!(before.0, Some(FileStatus::Deleted));

    let sha = sample.discard(path, cx).await;
    assert_eq!(sample.file(path, cx), None);
    assert_ne!(sample.on_disk(path), Version::Missing);

    let undo = sample.projects.update(cx, |projects, cx| {
        projects.undo_discard(&sample.root, &sha, cx)
    });
    undo.await.unwrap();
    assert_eq!(sample.file(path, cx), Some(before));
}

#[gpui::test]
async fn edits_that_arent_saved_are_saved_first_and_come_back(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let key = FileKey {
        source: Source::Uncommitted,
        path: COLORS.into(),
    };
    let open = sample.projects.update(cx, |projects, cx| {
        projects.open_document(sample.root.clone(), key.clone(), cx)
    });
    let document = open.await.document().unwrap().clone();
    document.update(cx, |document, cx| document.edit(0..0, "// typed\n", cx));
    let typed = document.read_with(cx, |document, _| document.text().to_string());

    let sha = sample.discard(COLORS, cx).await;
    cx.run_until_parked();
    document.read_with(cx, |document, _| {
        assert!(!document.is_dirty());
        assert_ne!(
            document.text().to_string(),
            typed,
            "it still shows the edits"
        );
    });

    let undo = sample.projects.update(cx, |projects, cx| {
        projects.undo_discard(&sample.root, &sha, cx)
    });
    undo.await.unwrap();
    cx.run_until_parked();
    assert_eq!(sample.on_disk(COLORS), Version::Text(typed.clone()));
    document.read_with(cx, |document, _| {
        assert_eq!(document.text().to_string(), typed)
    });
}

#[gpui::test]
async fn a_file_that_cant_be_saved_stops_the_discard(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let key = FileKey {
        source: Source::Uncommitted,
        path: COLORS.into(),
    };
    let open = sample.projects.update(cx, |projects, cx| {
        projects.open_document(sample.root.clone(), key.clone(), cx)
    });
    let document = open.await.document().unwrap().clone();
    document.update(cx, |document, cx| document.edit(0..0, "// typed\n", cx));
    let elsewhere = "changed by another program\n";
    (sample.git)
        .write_file(&sample.root, Path::new(COLORS), elsewhere.as_bytes())
        .unwrap();

    let discard = sample.projects.update(cx, |projects, cx| {
        projects.discard(&sample.root, &[COLORS.into()], cx)
    });
    assert!(discard.await.is_err());
    assert_eq!(sample.pending(cx), 0);
    assert_eq!(sample.on_disk(COLORS), Version::Text(elsewhere.into()));
    assert!(document.read_with(cx, |document, _| document.is_dirty()));
}
