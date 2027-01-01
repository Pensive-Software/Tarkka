use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    FileChange, FileKey, Source,
    fixtures::{
        self, FAKE_SERVER, FakeGit, FakeLanguageServers, LANGUAGE_SAMPLE, RefusedWrite, TARKKA,
        TARKKA_ROOT,
    },
};

#[test]
fn the_file_reads_back_what_it_wrote() {
    let trusted = TrustedRepositories::new([
        ("/code/b \"quoted\"", "b key"),
        ("/code/a", "a key"),
        ("C:\\code\\c", "c key"),
    ]);
    let text = trusted.to_text();
    assert_eq!(TrustedRepositories::parse(&text).unwrap(), trusted);
    assert!(
        !text.contains("a key"),
        "the file holds a hash, not the key"
    );
    assert_eq!(
        TrustedRepositories::parse("").unwrap(),
        TrustedRepositories::default()
    );
    assert!(TrustedRepositories::parse("repositories = \"/code/a\"").is_err());
}

#[gpui::test]
fn a_root_listed_before_keys_trusts_nothing(cx: &mut gpui::App) {
    let old = TrustedRepositories::parse("repositories = [\"~/Projects/tarkka\"]").unwrap();
    let mut projects = fixtures::projects(cx);
    projects.insert_trusted(old.clone());
    assert_eq!(projects.trusts(TARKKA), Some(false));
    assert_eq!(TrustedRepositories::parse(&old.to_text()).unwrap(), old);
}

#[test]
fn an_older_tarkka_still_finds_every_root() {
    let text = TrustedRepositories::new([("/code/a", "a key")]).to_text();
    let table: toml::Table = text.parse().unwrap();
    assert_eq!(table["repositories"], toml::Value::from(vec!["/code/a"]));
}

/// The tarkka sample opened on `git` with the fake server, and the sample Rust file open in
/// its root.
async fn open_sample(
    git: Arc<FakeGit>,
    trusted: TrustedRepositories,
    cx: &mut TestAppContext,
) -> (Entity<Projects>, Entity<crate::Document>) {
    let projects = cx.new(|cx| {
        let mut projects = Projects::new(git);
        projects.insert_trusted(trusted);
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx);
        projects
    });
    let open = projects.update(cx, |projects, cx| projects.open(TARKKA_ROOT.into(), cx));
    open.await.unwrap();
    let key = FileKey {
        source: Source::Uncommitted,
        path: LANGUAGE_SAMPLE.into(),
    };
    let document = projects
        .update(cx, |projects, cx| {
            projects.open_document(TARKKA_ROOT.into(), key.clone(), cx)
        })
        .await
        .document()
        .unwrap()
        .clone();
    cx.run_until_parked();
    (projects, document)
}

fn server(document: &Entity<crate::Document>, cx: &TestAppContext) -> Option<String> {
    document.read_with(cx, |document, _| document.language_server().map(Into::into))
}

#[gpui::test]
async fn no_server_starts_until_the_repository_is_trusted(cx: &mut TestAppContext) {
    let (projects, document) =
        open_sample(Arc::default(), TrustedRepositories::default(), cx).await;
    assert_eq!(server(&document, cx), None);
    projects.read_with(cx, |projects, _| {
        assert_eq!(projects.trusts(TARKKA), Some(false))
    });

    let trust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, true, cx));
    trust.await.unwrap();
    cx.run_until_parked();
    assert_eq!(server(&document, cx).as_deref(), Some(FAKE_SERVER));
}

#[gpui::test]
async fn another_repository_where_a_trusted_one_was_isnt_trusted(cx: &mut TestAppContext) {
    // The sample was trusted, then deleted, and something else cloned in its place.
    let git = Arc::new(FakeGit::default());
    git.replace(Path::new(TARKKA_ROOT));
    let (projects, document) = open_sample(git, fixtures::trusted(), cx).await;
    projects.read_with(cx, |projects, _| {
        assert_eq!(projects.trusts(TARKKA), Some(false))
    });
    assert_eq!(server(&document, cx), None);
}

#[gpui::test]
async fn a_repository_replaced_while_open_stops_being_trusted(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let (projects, document) = open_sample(git.clone(), fixtures::trusted(), cx).await;
    assert_eq!(server(&document, cx).as_deref(), Some(FAKE_SERVER));
    let read = projects.update(cx, |projects, cx| {
        projects.read_changes(TARKKA_ROOT.into(), cx)
    });
    read.await.unwrap();

    git.replace(Path::new(TARKKA_ROOT));
    projects.update(cx, |projects, cx| projects.read_worktrees(TARKKA, cx));
    cx.run_until_parked();
    projects.read_with(cx, |projects, _| {
        assert_eq!(projects.trusts(TARKKA), Some(false))
    });
    assert_eq!(server(&document, cx), None);
    // The refresh that found it replaced read it as trusted, as it began before knowing, and
    // may have finished last. Reads from then on are restricted.
    projects.update(cx, |projects, cx| {
        projects.refresh(TARKKA, TARKKA_ROOT.into(), cx)
    });
    cx.run_until_parked();
    let read_with = git.read_with(Path::new(TARKKA_ROOT), None);
    assert_eq!(read_with, Some(Trust::Restricted));
}

/// Coming back to a window reads everything again and fetches, all at once, and each runs in
/// whatever order the seed gives.
#[gpui::test(iterations = 20)]
async fn nothing_runs_as_trusted_in_a_repository_replaced_while_away(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let (projects, _document) = open_sample(git.clone(), fixtures::trusted(), cx).await;
    let read = projects.update(cx, |projects, cx| projects.read_unmerged(TARKKA, cx));
    read.await.unwrap();
    let root = Path::new(TARKKA_ROOT);

    git.replace(root);
    projects.update(cx, |projects, cx| {
        projects.refresh(TARKKA, root.into(), cx);
        projects.fetch_in_background(root, cx);
    });
    cx.run_until_parked();

    assert_eq!(git.wrongly_trusted(), Vec::<&str>::new());
    assert_eq!(git.read_with(root, None), Some(Trust::Restricted));
    assert_eq!(git.reached_remote(), []);
    projects.read_with(cx, |projects, _| {
        assert_eq!(projects.trusts(TARKKA), Some(false))
    });
}

#[gpui::test]
async fn a_write_is_refused_in_a_repository_replaced_since_it_was_asked_for(
    cx: &mut TestAppContext,
) {
    let git = Arc::new(FakeGit::default());
    let (projects, _document) = open_sample(git.clone(), fixtures::trusted(), cx).await;
    let root = Path::new(TARKKA_ROOT);
    let commit = projects.update(cx, |projects, cx| {
        projects.commit(root, "Meant for the other one".into(), Vec::new(), cx)
    });
    git.replace(root);
    let error = commit.await.unwrap_err();
    assert!(error.to_string().contains("isn't trusted"), "{error}");
}

#[gpui::test]
async fn no_server_starts_in_a_repository_replaced_since_it_was_read(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|cx| {
        let mut projects = Projects::new(git.clone());
        projects.insert_trusted(fixtures::trusted());
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx);
        projects
    });
    let open = projects.update(cx, |projects, cx| projects.open(TARKKA_ROOT.into(), cx));
    open.await.unwrap();

    git.replace(Path::new(TARKKA_ROOT));
    let key = FileKey {
        source: Source::Uncommitted,
        path: LANGUAGE_SAMPLE.into(),
    };
    let open = projects.update(cx, |projects, cx| {
        projects.open_document(TARKKA_ROOT.into(), key, cx)
    });
    let opened = open.await;
    cx.run_until_parked();
    assert_eq!(server(opened.document().unwrap(), cx), None);
}

#[gpui::test]
async fn a_key_that_cant_be_kept_leaves_the_repository_restricted(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    git.replace(Path::new(TARKKA_ROOT));
    git.refuse_writes(Some(RefusedWrite::TrustKey));
    let (projects, document) = open_sample(git, TrustedRepositories::default(), cx).await;
    let trust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, true, cx));
    assert!(trust.await.is_err());
    cx.run_until_parked();
    projects.read_with(cx, |projects, _| {
        assert_eq!(projects.trusts(TARKKA), Some(false));
        assert_eq!(
            projects.trusted_repositories(),
            Some(&TrustedRepositories::default())
        );
    });
    assert_eq!(server(&document, cx), None);
}

#[gpui::test]
async fn a_repository_stays_trusted_after_a_restart(cx: &mut TestAppContext) {
    // Without a key yet, as a repository the user hasn't trusted has.
    let git = Arc::new(FakeGit::default());
    git.replace(Path::new(TARKKA_ROOT));
    let (projects, _) = open_sample(git.clone(), TrustedRepositories::default(), cx).await;
    let trust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, true, cx));
    trust.await.unwrap();
    let saved = projects.read_with(cx, |projects, _| {
        projects.trusted_repositories().unwrap().to_text()
    });

    let restarted = TrustedRepositories::parse(&saved).unwrap();
    let (projects, document) = open_sample(git, restarted, cx).await;
    projects.read_with(cx, |projects, _| {
        assert_eq!(projects.trusts(TARKKA), Some(true))
    });
    assert_eq!(server(&document, cx).as_deref(), Some(FAKE_SERVER));
}

#[gpui::test]
async fn stopping_trust_stops_the_server_and_forgets_what_it_said(cx: &mut TestAppContext) {
    let (projects, document) = open_sample(Arc::default(), fixtures::trusted(), cx).await;
    assert_eq!(server(&document, cx).as_deref(), Some(FAKE_SERVER));

    let trust = projects.update(cx, |projects, cx| projects.set_trust(TARKKA, false, cx));
    trust.await.unwrap();
    cx.run_until_parked();
    assert_eq!(server(&document, cx), None);
    document.read_with(cx, |document, _| assert!(document.diagnostics().is_empty()));
}

#[gpui::test]
fn nothing_is_trusted_before_the_list_is_known(cx: &mut gpui::App) {
    let tarkka = fixtures::projects(cx)
        .project(TARKKA)
        .unwrap()
        .repository
        .clone();
    let mut projects = Projects::new(Arc::new(FakeGit::default()));
    let project = projects.add(tarkka, std::time::SystemTime::UNIX_EPOCH);
    assert_eq!(projects.trusts(project), None);
    assert_eq!(projects.trust(Path::new(TARKKA_ROOT)), Trust::Restricted);
}

#[gpui::test]
fn every_worktree_of_a_trusted_repository_is_trusted_and_nothing_else(cx: &mut gpui::App) {
    let mut projects = fixtures::projects(cx);
    projects.insert_trusted(TrustedRepositories::new([(
        TARKKA_ROOT,
        fixtures::trust_key(TARKKA_ROOT),
    )]));
    let tarkka = projects.project(TARKKA).unwrap().repository.clone();
    assert!(
        tarkka.worktrees.len() > 1,
        "the sample needs a linked worktree"
    );
    for worktree in &tarkka.worktrees {
        assert_eq!(
            projects.trust(&worktree.path),
            Trust::Trusted,
            "{}",
            worktree.path.display()
        );
    }
    // A copy of it elsewhere, or a folder under it that isn't a worktree, isn't trusted.
    let elsewhere = Path::new("/elsewhere/tarkka");
    assert_eq!(projects.trust(elsewhere), Trust::Restricted);
    let folder = Path::new(TARKKA_ROOT).join("crates");
    assert_eq!(projects.trust(&folder), Trust::Restricted);
}

#[gpui::test]
async fn an_untrusted_repository_is_read_but_never_changed(cx: &mut TestAppContext) {
    let root = PathBuf::from(TARKKA_ROOT);
    let projects = cx.new(|_| {
        let mut projects = Projects::new(Arc::new(FakeGit::default()));
        projects.insert_trusted(TrustedRepositories::default());
        projects
    });
    let read = projects.update(cx, |projects, cx| projects.read_changes(root.clone(), cx));
    read.await.unwrap();
    let staging = |cx: &mut TestAppContext| -> Vec<_> {
        projects.read_with(cx, |projects, cx| {
            let changes = projects.changes(&root, cx).unwrap();
            changes
                .uncommitted
                .iter()
                .map(FileChange::staging)
                .collect()
        })
    };
    let before = staging(cx);

    let commit = projects.update(cx, |projects, cx| {
        projects.set_all_staged(&root, true, cx);
        projects.commit(&root, "Untrusted".into(), Vec::new(), cx)
    });
    let error = commit.await.unwrap_err();
    assert!(error.to_string().contains("isn't trusted"), "{error}");
    cx.run_until_parked();
    assert_eq!(staging(cx), before);
}

#[gpui::test]
async fn what_was_read_before_trust_is_read_again_with_it(cx: &mut TestAppContext) {
    let root = PathBuf::from(TARKKA_ROOT);
    let git = Arc::new(FakeGit::default());
    // Before the list is read, nothing is trusted.
    let tarkka = git.repository(&root, Trust::Restricted).unwrap();
    let projects = cx.new(|_| {
        let mut projects = Projects::new(git.clone());
        projects.add(tarkka, std::time::SystemTime::UNIX_EPOCH);
        projects
    });
    let read = projects.update(cx, |projects, cx| projects.read_changes(root.clone(), cx));
    read.await.unwrap();
    let committed = FileKey {
        source: Source::Commit("6284693".into()),
        path: "crates/model/src/projects.rs".into(),
    };
    let open = projects.update(cx, |projects, cx| {
        projects.open_document(root.clone(), committed.clone(), cx)
    });
    let opened = open.await;
    assert!(opened.document().is_some());
    let read_with =
        || [None, Some(committed.path.as_path())].map(|file| git.read_with(&root, file));
    assert_eq!(read_with(), [Some(Trust::Restricted); 2]);

    projects.update(cx, |projects, cx| {
        projects.set_trusted_repositories(fixtures::trusted(), cx)
    });
    cx.run_until_parked();
    assert_eq!(read_with(), [Some(Trust::Trusted); 2]);
}

#[gpui::test]
async fn only_a_change_of_trust_is_announced(cx: &mut TestAppContext) {
    let projects = cx.new(|cx| fixtures::projects(cx));
    let announced = Rc::new(Cell::new(0));
    cx.update(|cx| {
        let announced = announced.clone();
        cx.subscribe(&projects, move |_, event, _| {
            if let ProjectsEvent::TrustChanged = event {
                announced.set(announced.get() + 1);
            }
        })
        .detach();
    });
    // The samples are trusted already.
    let set = |trusted, cx: &mut TestAppContext| {
        projects.update(cx, |projects, cx| projects.set_trust(TARKKA, trusted, cx))
    };
    set(true, cx).await.unwrap();
    cx.run_until_parked();
    assert_eq!(announced.get(), 0);
    set(false, cx).await.unwrap();
    cx.run_until_parked();
    assert_eq!(announced.get(), 1);
}
