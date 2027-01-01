use std::{cell::Cell, path::Path, rc::Rc};

use gpui::{App, AppContext as _, TestAppContext};

use super::*;
use crate::{
    Earlier, FileStatus, Head, Notices, Staging, TrustedRepositories,
    fixtures::{self, FakeGit, RefusedWrite, RemoteCall},
};

#[gpui::test]
fn a_read_that_started_before_staging_cant_unstage(cx: &mut gpui::App) {
    let mut projects = Projects::new(Arc::new(FakeGit::default()));
    let root = Path::new(fixtures::TARKKA_ROOT);
    projects.insert_changes(root, Load::Ready(fixtures::changes()), cx);
    let started = projects.start_read(root, cx);
    let paths: Vec<_> = (projects.changes(root, cx).unwrap().uncommitted)
        .iter()
        .map(|file| file.path.clone())
        .collect();
    projects.update_worktree(root, cx, |state, _| {
        state.show(|changes| changes.set_staged_paths(&paths, true))
    });
    // It read the index before the staging was written.
    assert!(!projects.finish_read(root, started, Load::Ready(fixtures::changes()), cx));
    assert_eq!(
        projects.changes(root, cx).unwrap().staging(),
        Staging::Staged
    );
}

#[gpui::test]
async fn staging_is_written_to_git_and_survives_the_next_read(cx: &mut TestAppContext) {
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    let staging = |cx: &mut TestAppContext, path: &Path| {
        projects.read_with(cx, |projects, cx| {
            projects
                .changes(&root, cx)
                .unwrap()
                .file(path)
                .unwrap()
                .staging()
        })
    };
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    let path = projects.read_with(cx, |projects, cx| {
        let changes = projects.changes(&root, cx).unwrap();
        let unstaged = changes.uncommitted.iter();
        let mut unstaged = unstaged.filter(|file| file.staging() == Staging::Unstaged);
        unstaged.next().unwrap().path.clone()
    });

    projects.update(cx, |projects, cx| {
        projects.set_staged(&root, &path, true, cx)
    });
    assert_eq!(staging(cx, &path), Staging::Staged);
    cx.run_until_parked();
    // Saving a file reads the changes again, as here.
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    assert_eq!(staging(cx, &path), Staging::Staged);
}

#[gpui::test]
async fn a_commit_waits_for_the_staging_before_it(cx: &mut TestAppContext) {
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    let path = projects.read_with(cx, |projects, cx| {
        let changes = projects.changes(&root, cx).unwrap();
        let mut uncommitted = changes.uncommitted.iter();
        let unstaged = uncommitted.find(|file| file.staging() == Staging::Unstaged);
        unstaged.unwrap().path.clone()
    });
    projects.update(cx, |projects, cx| {
        projects.set_all_staged(&root, false, cx);
        projects.set_staged(&root, &path, true, cx);
    });
    let commit = projects.update(cx, |projects, cx| {
        projects.commit(&root, "Stage, then commit".into(), Vec::new(), cx)
    });
    commit.await.unwrap();
    projects.read_with(cx, |projects, cx| {
        let changes = projects.changes(&root, cx).unwrap();
        assert_eq!(changes.commits[0].title, "Stage, then commit");
        assert!(changes.file(&path).is_none());
    });
}

/// Settled as the branch had it, the file has left the uncommitted ones by the time it's reopened.
#[gpui::test]
async fn a_settled_file_shows_as_conflicted_again_at_once_and_once_git_has_it(
    cx: &mut TestAppContext,
) {
    let root = PathBuf::from(fixtures::DOTFILES_ROOT);
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    let path = Path::new(".wezterm.lua");
    projects
        .update(cx, |projects, cx| {
            projects.merge(&root, fixtures::WORK_SETUP.into(), cx)
        })
        .await
        .unwrap();
    projects.update(cx, |projects, cx| projects.mark_resolved(&root, path, cx));
    cx.run_until_parked();
    let listed = |projects: &Projects, cx: &App| {
        let changes = projects.changes(&root, cx).unwrap();
        let files = changes.uncommitted.iter();
        files
            .map(|file| (file.path.clone(), file.status()))
            .collect::<Vec<_>>()
    };
    let settled = projects.read_with(cx, listed);
    assert!(settled.iter().all(|(listed, _)| listed != path));

    let shown = projects.update(cx, |projects, cx| {
        projects.reopen_conflict(&root, path, None, cx);
        listed(projects, cx)
    });
    assert!(shown.contains(&(path.to_path_buf(), FileStatus::Conflicted)));
    cx.run_until_parked();
    assert_eq!(projects.read_with(cx, listed), shown);
}

/// Settling a file and taking that back at once leaves the first write to finish after both show.
#[gpui::test]
async fn a_read_between_two_writes_cant_show_what_the_second_undoes(cx: &mut TestAppContext) {
    let root = PathBuf::from(fixtures::HARBOR_ROOT);
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    let path = Path::new(fixtures::CONFLICTED_SAMPLE);
    projects
        .update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
        .await
        .unwrap();
    let state = projects.update(cx, |projects, cx| projects.worktree(&root, cx));
    let is_conflicted = move |state: &WorktreeState| {
        let file = state.changes().and_then(|changes| changes.file(path));
        file.is_some_and(FileChange::is_conflicted)
    };
    projects.update(cx, |projects, cx| {
        projects.mark_resolved(&root, path, cx);
        projects.reopen_conflict(&root, path, None, cx);
    });
    let settled = Rc::new(Cell::new(false));
    let _shown = cx.update(|cx| {
        let settled = settled.clone();
        cx.observe(&state, move |state, cx| {
            settled.set(settled.get() || !is_conflicted(state.read(cx)))
        })
    });
    cx.run_until_parked();
    assert!(!settled.get(), "it showed as settled in between");
    assert!(state.read_with(cx, |state, _| is_conflicted(state)));
}

#[gpui::test]
async fn a_merge_left_to_finish_is_kept_from_a_stash(cx: &mut TestAppContext) {
    let root = PathBuf::from("~/code/harbor");
    let git = Arc::new(fixtures::FakeGit::default());
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    let conflicted = [PathBuf::from("src/gui/scale.rs")];
    GitBackend::set_staged(&*git, &root, Trust::Trusted, &conflicted, true).unwrap();
    let read = |cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| projects.read_changes(root.clone(), cx))
    };
    read(cx).await.unwrap();
    let stashed = projects.update(cx, |projects, cx| projects.stash(&root, Vec::new(), cx));
    assert!(stashed.await.is_err(), "stashed a merge left to finish");
    read(cx).await.unwrap();
    projects.read_with(cx, |projects, cx| {
        assert!(projects.changes(&root, cx).unwrap().merging().is_some());
    });
}

#[gpui::test]
async fn a_worktrees_head_follows_a_commit_on_no_branch_and_a_rebase(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    let head = |project, root: &Path, cx: &mut TestAppContext| {
        cx.run_until_parked();
        projects.read_with(cx, |projects, _| projects.head(project, root).cloned())
    };

    let detached = Path::new(fixtures::TARKKA_DETACHED);
    let before = head(fixtures::TARKKA, detached, cx);
    let file = PathBuf::from("found.txt");
    git.create_file(detached, &file).unwrap();
    GitBackend::set_staged(&*git, detached, Trust::Trusted, &[file], true).unwrap();
    let commit = projects.update(cx, |projects, cx| {
        projects.commit(detached, "Found it".into(), Vec::new(), cx)
    });
    commit.await.unwrap();
    let after = head(fixtures::TARKKA, detached, cx);
    assert!(matches!(after, Some(Head::Detached(_))));
    assert_ne!(after, before);

    let root = Path::new(fixtures::HARBOR_ROOT);
    let branch = SharedString::from("morgan/ui-scaling");
    let stops = projects.update(cx, |projects, cx| {
        let git = git.clone();
        projects.write(
            root,
            "Couldn't pull".into(),
            Touches::Files,
            cx,
            move |_, root, _| {
                git.start_rebase(root, fixtures::rebasing());
                Ok(())
            },
        )
    });
    stops.await.unwrap();
    let rebasing = Some(Head::Rebasing(branch.clone()));
    assert_eq!(head(fixtures::HARBOR, root, cx), rebasing);
    let abort = projects.update(cx, |projects, cx| projects.abort_rebase(root, cx));
    abort.await.unwrap();
    assert_eq!(head(fixtures::HARBOR, root, cx), Some(Head::Branch(branch)));
}

#[gpui::test]
async fn a_fetch_that_finishes_says_when_and_one_that_fails_does_not(cx: &mut TestAppContext) {
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    let at = fixtures::as_of();
    let fetched = |cx: &mut TestAppContext| {
        projects.read_with(cx, |projects, _| projects.fetched(fixtures::TARKKA))
    };
    assert_eq!(fetched(cx), None);
    projects.update(cx, |projects, cx| {
        projects.as_of = Some(at);
        projects.fetch_in_background(&root, cx);
    });
    cx.run_until_parked();
    assert_eq!(fetched(cx), Some(at), "a background fetch");

    let later = at + Duration::from_secs(60);
    git.refuse_writes(Some(RefusedWrite::Fetch));
    let fetch = projects.update(cx, |projects, cx| {
        projects.as_of = Some(later);
        projects.fetch(&root, cx)
    });
    assert!(fetch.await.is_err());
    assert_eq!(fetched(cx), Some(at), "a fetch that failed");
    git.refuse_writes(None);
    let fetch = projects.update(cx, |projects, cx| projects.fetch(&root, cx));
    fetch.await.unwrap();
    assert_eq!(fetched(cx), Some(later), "the user's fetch");
}

/// Every fetch that runs fails, so each shows in the notices: held without a toast, and in
/// place of the one before.
#[gpui::test]
async fn a_background_fetch_waits_between_runs_and_fails_quietly(cx: &mut TestAppContext) {
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let git = Arc::new(FakeGit::default());
    git.refuse_writes(Some(RefusedWrite::Fetch));
    let projects = cx.new(|_| fixtures::trusting(git));
    let at = fixtures::as_of();
    let every = BACKGROUND_FETCH_EVERY;
    let second = Duration::from_secs(1);
    let fetch_at = |after: Duration, cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| {
            projects.as_of = Some(at + after);
            projects.fetch_in_background(&root, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let notices = Notices::global(cx).read(cx);
            let counts = notices
                .held()
                .iter()
                .map(|held| held.count)
                .collect::<Vec<_>>();
            (notices.errors_reported(), counts, notices.toasts().len())
        })
    };

    assert_eq!(fetch_at(Duration::ZERO, cx), (1, vec![1], 0));
    assert_eq!(
        fetch_at(every - second, cx),
        (1, vec![1], 0),
        "fetched again too soon"
    );
    assert_eq!(fetch_at(every, cx), (2, vec![1], 0));

    projects.update(cx, |projects, cx| {
        projects.set_trusted_repositories(TrustedRepositories::default(), cx)
    });
    assert_eq!(
        fetch_at(every * 2, cx),
        (2, vec![1], 0),
        "fetched in a repository that isn't trusted"
    );
    projects.update(cx, |projects, cx| {
        projects.set_trusted_repositories(fixtures::trusted(), cx)
    });
    assert_eq!(
        fetch_at(every * 2 + second, cx),
        (3, vec![1], 0),
        "the skipped fetch started the wait over"
    );
}

/// A commit clicked while a background fetch runs waits for nothing but the writes before it.
/// The fake answers at once, so this checks the fetch takes no place in that line.
#[gpui::test]
async fn a_background_fetch_stays_out_of_the_write_queue(cx: &mut TestAppContext) {
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    projects.update(cx, |projects, cx| {
        projects.fetch_in_background(&root, cx);
        assert!(
            !projects.writes.is_busy(),
            "the fetch is in line with the writes"
        );
    });
}

/// Git fails one of two fetches of a remote that overlap, so the user's pull waits for the
/// background fetch, and a background fetch never starts beside the user's pull. The test
/// executor never runs two Git calls at once, so the first half only checks the order.
#[gpui::test]
async fn a_pull_and_a_background_fetch_never_overlap(cx: &mut TestAppContext) {
    let root = PathBuf::from(fixtures::TARKKA_ROOT);
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    let pull = projects.update(cx, |projects, cx| {
        projects.as_of = Some(fixtures::as_of());
        projects.fetch_in_background(&root, cx);
        projects.pull(&root, cx)
    });
    pull.await.unwrap();
    let background = RemoteCall::Fetch(Prompts::Never);
    assert_eq!(git.reached_remote(), [background, RemoteCall::Pull]);

    let pull = projects.update(cx, |projects, cx| {
        projects.as_of = Some(fixtures::as_of() + BACKGROUND_FETCH_EVERY);
        let pull = projects.pull(&root, cx);
        projects.fetch_in_background(&root, cx);
        pull
    });
    pull.await.unwrap();
    cx.run_until_parked();
    let calls = git.reached_remote();
    assert_eq!(calls[2..], [RemoteCall::Pull], "fetched beside the pull");
}

/// It could be edited since, or a submodule, whose folder stays at the commit it was at.
#[gpui::test]
async fn staging_everything_leaves_what_a_merge_brought_in_as_it_came(cx: &mut TestAppContext) {
    let (root, config) = (
        Path::new(fixtures::DOTFILES_ROOT),
        Path::new(".config/ghostty/config"),
    );
    let git = Arc::<FakeGit>::default();
    let projects = cx.new(|_| fixtures::trusting(git.clone()));
    let merge = projects.update(cx, |projects, cx| {
        projects.merge(root, fixtures::WORK_SETUP.into(), cx)
    });
    merge.await.unwrap();
    cx.run_until_parked();
    git.write_file(root, config, b"edited\n").unwrap();
    projects.update(cx, |projects, cx| {
        projects.set_all_staged(root, true, cx);
    });
    cx.run_until_parked();
    let changes = git.changes(root, Trust::Trusted, Earlier::up_to(0), None);
    let file = changes.unwrap().file(config).unwrap().clone();
    assert_eq!(file.staging(), Staging::Partly);
}

/// .config/ghostty/config is only on work-setup.
#[gpui::test]
async fn what_a_merge_brings_in_is_listed_until_its_aborted(cx: &mut TestAppContext) {
    let root = Path::new(fixtures::DOTFILES_ROOT);
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    let lists_it = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        projects.read_with(cx, |projects, cx| {
            let files = projects.read_worktree(root, cx).unwrap().files();
            files.unwrap().lists(Path::new(".config/ghostty/config"))
        })
    };
    let merge = projects.update(cx, |projects, cx| {
        projects.merge(root, fixtures::WORK_SETUP.into(), cx)
    });
    merge.await.unwrap();
    assert!(lists_it(cx));

    let abort = projects.update(cx, |projects, cx| projects.abort_merge(root, cx));
    abort.await.unwrap();
    assert!(!lists_it(cx));
}
