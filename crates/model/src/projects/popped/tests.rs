use std::{path::PathBuf, sync::Arc};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    ConflictSide, GitBackend as _, Notices,
    Trust::Trusted,
    Version,
    fixtures::{self, FakeGit},
};

const FILE: &str = "notes.md";
const NEW_FILE: &str = "new.md";

/// The dotfiles with a stash that conflicts with the newest commit, and has a new file too.
struct Sample {
    git: Arc<FakeGit>,
    projects: Entity<Projects>,
    root: PathBuf,
    stash: SharedString,
}

impl Sample {
    async fn read(cx: &mut TestAppContext) -> Self {
        let git = Arc::new(FakeGit::default());
        let projects = cx.new(|_| fixtures::trusting(git.clone()));
        let mut sample = Self {
            git,
            projects,
            root: fixtures::DOTFILES_ROOT.into(),
            stash: SharedString::default(),
        };
        sample.commit("base\n");
        sample.write(FILE, "stashed\n");
        sample.write(NEW_FILE, "stashed\n");
        (sample.git)
            .stash(&sample.root, Trusted, "Stashed")
            .unwrap();
        sample.commit("committed\n");
        sample.catch_up(cx).await;
        sample.stash = sample.stashes(cx)[0].clone();
        sample
    }

    fn write(&self, path: &str, text: &str) {
        let written = (self.git).write_file(&self.root, Path::new(path), text.as_bytes());
        written.unwrap();
    }

    fn commit(&self, text: &str) {
        self.write(FILE, text);
        let staged = (self.git).set_staged(&self.root, Trusted, &[FILE.into()], true);
        staged.unwrap();
        self.git.commit(&self.root, Trusted, "Notes").unwrap();
    }

    async fn catch_up(&self, cx: &mut TestAppContext) {
        let read = (self.projects).update(cx, |it, cx| it.read_changes(self.root.clone(), cx));
        read.await.unwrap();
    }

    async fn restore(&self, restore: Restore, cx: &mut TestAppContext) {
        let restored = self.projects.update(cx, |projects, cx| {
            projects.restore_stash(&self.root, self.stash.clone(), restore, cx)
        });
        let restored = restored.await.unwrap();
        assert!(matches!(restored, Restored::Conflicted { .. }));
    }

    fn stashes(&self, cx: &mut TestAppContext) -> Vec<SharedString> {
        self.projects.read_with(cx, |projects, cx| {
            let stashes = &projects.changes(&self.root, cx).unwrap().stashes;
            stashes.iter().map(|stash| stash.sha.clone()).collect()
        })
    }

    /// The stash that ending the conflicts drops.
    fn popped(&self, cx: &mut TestAppContext) -> Option<SharedString> {
        self.projects.read_with(cx, |projects, cx| {
            let state = projects.read_worktree(&self.root, cx).unwrap();
            state.popped().map(|popped| popped.sha.clone())
        })
    }
}

fn warnings(cx: &mut TestAppContext) -> usize {
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| notices.counts().1)
}

/// The same stash leaves the same conflicts, so they can't say which way it was brought back.
#[gpui::test]
async fn a_stash_applied_after_it_was_popped_is_kept(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let _open = sample
        .projects
        .read_with(cx, |it, _| it.claim_open(&sample.root));
    sample.restore(Restore::Pop, cx).await;
    assert_eq!(sample.popped(cx), Some(sample.stash.clone()));
    sample.git.put_back(&sample.root);
    sample.restore(Restore::Apply, cx).await;
    assert_eq!(sample.popped(cx), None);

    sample.git.put_back(&sample.root);
    sample.restore(Restore::Pop, cx).await;
    sample.git.put_back(&sample.root);
    sample.catch_up(cx).await;
    let applied = (sample.git).restore_stash(&sample.root, Trusted, &sample.stash, Restore::Apply);
    applied.unwrap();
    sample.catch_up(cx).await;
    assert_eq!(sample.popped(cx), None, "another program applied it");
    assert_eq!(warnings(cx), 0);
}

#[gpui::test]
async fn a_stash_that_didnt_all_come_back_is_kept(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    sample.write(NEW_FILE, "written since\n");
    sample.restore(Restore::Pop, cx).await;
    assert_eq!(sample.popped(cx), None);
    assert_eq!(warnings(cx), 1);
    let new_file = sample.git.read_file(&sample.root, Path::new(NEW_FILE));
    assert_eq!(new_file.unwrap(), Version::Text("written since\n".into()));
}

/// Its conflicts are the merge's then, which ends in a commit or an abort.
#[gpui::test]
async fn a_stash_popped_in_a_merge_is_kept(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let (git, root) = (&sample.git, &sample.root);
    git.merge(root, Trusted, fixtures::WORK_SETUP).unwrap();
    sample.catch_up(cx).await;
    let conflicted = sample.projects.read_with(cx, |projects, cx| {
        let in_progress = projects.changes(root, cx).unwrap().in_progress.clone();
        in_progress.unwrap().conflicted().to_vec()
    });
    for path in conflicted {
        let taken = git.take_side(root, Trusted, &path, ConflictSide::Ours);
        taken.unwrap();
    }
    sample.catch_up(cx).await;
    sample.restore(Restore::Pop, cx).await;
    assert_eq!(sample.popped(cx), None);
    assert_eq!(warnings(cx), 1);
}

#[gpui::test]
async fn a_discard_whose_undo_conflicts_is_dropped_with_them(cx: &mut TestAppContext) {
    let sample = Sample::read(cx).await;
    let before = sample.stashes(cx);
    sample.write(FILE, "discarded\n");
    sample.catch_up(cx).await;
    let discard = sample.projects.update(cx, |projects, cx| {
        projects.discard(&sample.root, &[FILE.into()], cx)
    });
    discard.await.unwrap();
    let discarded = sample.projects.read_with(cx, |projects, cx| {
        let state = projects.read_worktree(&sample.root, cx).unwrap();
        state.discarded().next().unwrap().sha.clone()
    });
    sample.commit("committed since\n");
    let undone = sample.projects.update(cx, |projects, cx| {
        projects.undo_discard(&sample.root, &discarded, cx)
    });
    undone.await.unwrap();
    assert_eq!(sample.popped(cx), Some(discarded));

    (sample.projects).update(cx, |it, cx| {
        it.mark_resolved(&sample.root, Path::new(FILE), cx)
    });
    let ended = sample.projects.update(cx, |projects, cx| {
        projects.end_settling(&sample.root, Restore::Pop, cx)
    });
    ended.await.unwrap();
    assert_eq!(sample.stashes(cx), before);
}
