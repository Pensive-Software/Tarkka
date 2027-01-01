use std::{path::Path, time::Duration};

use gpui::TestAppContext;

use super::*;
use crate::{
    GitBackend as _, ServerChoices, Version,
    fixtures::{
        self, FAKE_JAVA_SERVERS, FAKE_SERVER, FailingRead, FakeGit, FakeLanguageServers,
        LANGUAGE_SAMPLE, SYNTAX_SAMPLE, TARKKA,
    },
};

const COLORS: &str = "crates/theme/src/colors.rs";

fn uncommitted(path: &str) -> FileKey {
    FileKey {
        source: Source::Uncommitted,
        path: path.into(),
    }
}

fn open(projects: &Entity<Projects>, key: &FileKey, cx: &mut TestAppContext) -> Opening {
    projects.update(cx, |projects, cx| {
        projects.open_document(fixtures::TARKKA_ROOT.into(), key.clone(), cx)
    })
}

fn open_files(
    projects: &Entity<Projects>,
    paths: &[&str],
    cx: &mut TestAppContext,
) -> Vec<Opening> {
    projects.update(cx, |projects, cx| {
        let paths = paths.iter().map(PathBuf::from);
        let root = Path::new(fixtures::TARKKA_ROOT);
        projects.open_files(root, &Source::Uncommitted, paths, cx)
    })
}

fn is_open(projects: &Entity<Projects>, key: &FileKey, cx: &mut TestAppContext) -> bool {
    projects.read_with(cx, |projects, cx| {
        projects
            .read_worktree(Path::new(fixtures::TARKKA_ROOT), cx)
            .and_then(|state| state.document(key))
            .is_some()
    })
}

#[gpui::test]
async fn a_file_that_failed_to_open_opens_when_asked_again(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::failing(FailingRead::Versions));
    let projects = cx.new(|_| Projects::new(git.clone()));
    let key = uncommitted(COLORS);
    assert!(matches!(open(&projects, &key, cx).await, Load::Failed(_)));
    git.fail(None);
    assert!(open(&projects, &key, cx).await.document().is_some());
}

#[gpui::test]
async fn open_files_that_fail_to_refresh_share_one_notice(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| Projects::new(git.clone()));
    let first = open(&projects, &uncommitted(COLORS), cx).await;
    let second = open(&projects, &uncommitted(LANGUAGE_SAMPLE), cx).await;
    assert!(first.document().is_some() && second.document().is_some());
    git.fail(Some(FailingRead::Versions));
    let refresh = projects.update(cx, |projects, cx| {
        projects.refresh_documents(Path::new(fixtures::TARKKA_ROOT), |_| true, cx)
    });
    refresh.await;
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| assert_eq!(notices.held().len(), 1));
}

#[gpui::test]
async fn asking_again_while_a_file_opens_gives_the_same_document(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let key = uncommitted(COLORS);
    let first = open(&projects, &key, cx);
    let second = open(&projects, &key, cx);
    let (first, second) = (first.await, second.await);
    let third = open(&projects, &key, cx).await;
    let id = |opened: &Load<Opened>| opened.document().unwrap().entity_id();
    assert_eq!(id(&first), id(&second));
    assert_eq!(id(&first), id(&third));
}

#[gpui::test]
async fn files_opened_together_share_the_documents_of_ones_opened_alone(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let row = "crates/components/src/palette/row.rs";
    let already_open = open(&projects, &uncommitted(COLORS), cx).await;
    let still_opening = open(&projects, &uncommitted(LANGUAGE_SAMPLE), cx);
    let together = open_files(&projects, &[LANGUAGE_SAMPLE, row, COLORS], cx);
    let afterwards = open(&projects, &uncommitted(row), cx);
    let together = future::join_all(together).await;
    let alone = [still_opening.await, afterwards.await, already_open];
    for (together, alone) in together.iter().zip(&alone) {
        assert_eq!(together.document().unwrap(), alone.document().unwrap());
    }
}

#[gpui::test]
async fn files_opened_together_each_get_the_version_at_their_path(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let paths = [COLORS, LANGUAGE_SAMPLE];
    let opened = future::join_all(open_files(&projects, &paths, cx)).await;
    for (path, opened) in paths.iter().zip(&opened) {
        opened.document().unwrap().read_with(cx, |document, _| {
            let read = document.source_snapshot(crate::DocumentSide::New);
            assert_eq!(document.path(), Path::new(path));
            assert_eq!(read.source.path, Path::new(path));
        });
    }
}

#[gpui::test]
async fn a_document_closes_once_nothing_holds_it(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let key = uncommitted(COLORS);
    let opened = open(&projects, &key, cx).await;
    let document = opened.document().unwrap().downgrade();
    cx.run_until_parked();
    assert!(is_open(&projects, &key, cx));
    drop(opened);
    cx.run_until_parked();
    assert!(!is_open(&projects, &key, cx));
    assert!(document.upgrade().is_none());
}

#[gpui::test]
async fn edits_keep_a_document_open_until_they_are_saved(cx: &mut TestAppContext) {
    let git = Arc::new(FakeGit::default());
    let projects = cx.new(|_| Projects::new(git.clone()));
    let key = uncommitted(COLORS);
    let opened = open(&projects, &key, cx).await;
    let delay = Duration::from_millis(500);
    opened.document().unwrap().update(cx, |document, cx| {
        document.edit(0..0, "// typed\n", cx);
        document.save_after(delay, cx);
    });
    drop(opened);
    cx.run_until_parked();
    assert!(is_open(&projects, &key, cx), "closed before saving");
    cx.executor().advance_clock(delay);
    cx.run_until_parked();
    let on_disk = git.read_file(Path::new(fixtures::TARKKA_ROOT), Path::new(COLORS));
    assert!(matches!(on_disk.unwrap(), Version::Text(text) if text.starts_with("// typed")));
    assert!(!is_open(&projects, &key, cx));
}

#[gpui::test]
async fn a_save_being_waited_on_finishes_once_nothing_holds_the_document(cx: &mut TestAppContext) {
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let key = uncommitted(COLORS);
    let opened = open(&projects, &key, cx).await;
    let saved = opened.document().unwrap().update(cx, |document, cx| {
        document.edit(0..0, "// typed\n", cx);
        document.saved(cx)
    });
    drop(opened);
    assert!(saved.await, "the save was cancelled");
    cx.run_until_parked();
    assert!(!is_open(&projects, &key, cx));
}

#[gpui::test]
async fn a_closed_document_leaves_its_language_server(cx: &mut TestAppContext) {
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    projects.update(cx, |projects, cx| {
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx)
    });
    let key = uncommitted(LANGUAGE_SAMPLE);
    let server = |opened: &Load<Opened>, cx: &mut TestAppContext| {
        let document = opened.document().unwrap();
        document.read_with(cx, |document, _| {
            document.language_server().map(str::to_owned)
        })
    };
    let opened = open(&projects, &key, cx).await;
    cx.run_until_parked();
    assert_eq!(server(&opened, cx).as_deref(), Some(FAKE_SERVER));
    let closed = opened.document().unwrap().entity_id();
    drop(opened);
    cx.run_until_parked();
    let opened = open(&projects, &key, cx).await;
    cx.run_until_parked();
    assert_ne!(opened.document().unwrap().entity_id(), closed);
    // The server refuses a file it has open already.
    assert_eq!(server(&opened, cx).as_deref(), Some(FAKE_SERVER));
}

#[gpui::test]
async fn a_file_opened_with_others_joins_its_language_server_once_analyzed(
    cx: &mut TestAppContext,
) {
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    projects.update(cx, |projects, cx| {
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx)
    });
    let opened = future::join_all(open_files(&projects, &[LANGUAGE_SAMPLE], cx)).await;
    let document = opened[0].document().unwrap();
    let server = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        document.read_with(cx, |document, _| {
            document.language_server().map(str::to_owned)
        })
    };
    // Each of these looks again for documents a server should have.
    projects.update(cx, |projects, cx| {
        projects.set_languages(Arc::new(language::Registry::default()), cx);
        let root = Path::new(fixtures::TARKKA_ROOT);
        projects.refresh_documents(root, |_| true, cx).detach();
    });
    assert_eq!(server(cx), None);
    projects.update(cx, |projects, cx| {
        projects.analyze(Path::new(fixtures::TARKKA_ROOT), document, cx)
    });
    assert_eq!(server(cx).as_deref(), Some(FAKE_SERVER));
}

#[gpui::test]
async fn opening_a_committed_rename_uses_the_commits_original_path(cx: &mut TestAppContext) {
    let root = Path::new(fixtures::TARKKA_ROOT);
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    projects
        .update(cx, |projects, cx| {
            projects.read_commit(root, "6284693".into(), cx)
        })
        .await;
    let key = FileKey {
        source: Source::Commit("6284693".into()),
        path: "crates/model/src/projects.rs".into(),
    };
    let opened = open(&projects, &key, cx).await;
    let document = opened.document().unwrap();
    document.read_with(cx, |document, _| {
        let old = document.source_snapshot(crate::DocumentSide::Base);
        let new = document.source_snapshot(crate::DocumentSide::New);
        assert_eq!(old.source.path, Path::new("crates/model/src/workspace.rs"));
        assert_eq!(new.source.path, Path::new("crates/model/src/projects.rs"));
        assert!(old.present && new.present);
        assert!(!document.is_editable());
        assert_eq!(
            old.source.origin,
            crate::FileOrigin::Commit(Some("ef032a6".into()))
        );
        assert_eq!(
            new.source.origin,
            crate::FileOrigin::Commit(Some("6284693".into()))
        );
    });
}

#[gpui::test]
async fn catalog_changes_reach_open_and_pending_documents(cx: &mut TestAppContext) {
    use crate::DocumentSide;
    let projects = cx.new(|_| Projects::new(Arc::new(FakeGit::default())));
    let key = uncommitted(COLORS);
    let pending = open(&projects, &key, cx);
    let mut registry = language::Registry::default();
    registry
        .associate(language::Association::Extension("rs".into()), "text")
        .unwrap();
    projects.update(cx, |projects, cx| {
        projects.set_languages(Arc::new(registry), cx)
    });
    let opened = pending.await;
    let document = opened.document().unwrap();
    let before = document.read_with(cx, |document, _| {
        document.source_snapshot(DocumentSide::New)
    });
    assert_eq!(before.language.language.as_str(), "text");
    projects.update(cx, |projects, cx| {
        projects.set_languages(Arc::new(language::Registry::default()), cx)
    });
    let after = document.read_with(cx, |document, _| {
        document.source_snapshot(DocumentSide::New)
    });
    assert_eq!(after.language.language.as_str(), "rust");
    assert_eq!(after.text.stamp(), before.text.stamp());
    assert!(!after.same_input(&before));
}

/// Opens the file the sample Java server supplies, beside the sample Java file that names it.
async fn open_supplied(
    projects: &Entity<Projects>,
    cx: &mut TestAppContext,
) -> (Load<Opened>, FileKey, Load<Opened>) {
    let java = open(projects, &uncommitted(SYNTAX_SAMPLE), cx).await;
    cx.run_until_parked();
    let document = java.document().unwrap().clone();
    let answer = document.update(cx, |document, cx| {
        let at = document.text().to_string().find("Object").unwrap();
        document.definition(at, cx)
    });
    let (key, offset) = answer.await.unwrap();
    assert_eq!(key.as_supplied(), Some(&fixtures::supplied_object()));
    let supplied = open(projects, &key, cx).await;
    cx.run_until_parked();
    let text = text_of(&supplied, cx);
    assert!(text[offset..].starts_with("Object {"));
    (java, key, supplied)
}

fn text_of(opened: &Load<Opened>, cx: &mut TestAppContext) -> String {
    let document = opened.document().unwrap();
    document.read_with(cx, |document, _| document.text().to_string())
}

fn server_of(opened: &Load<Opened>, cx: &mut TestAppContext) -> Option<String> {
    cx.run_until_parked();
    let document = opened.document().unwrap();
    document.read_with(cx, |document, _| {
        document.language_server().map(str::to_owned)
    })
}

#[gpui::test]
async fn a_file_a_server_supplies_is_only_read_and_never_follows_git(cx: &mut TestAppContext) {
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    projects.update(cx, |projects, cx| {
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx)
    });
    let (_java, key, supplied) = open_supplied(&projects, cx).await;
    let before = text_of(&supplied, cx);
    let document = supplied.document().unwrap().clone();
    let hover = document.update(cx, |document, cx| {
        assert!(!document.is_editable());
        assert!(document.diff().changes.is_empty());
        assert!(document.diagnostics().is_empty());
        assert!(document.edit(0..0, "mine", cx).is_none());
        document.save(cx);
        document.revert(cx).detach();
        let object = before.find("Object other").unwrap();
        document.hover(object, cx)
    });
    let hover = hover.await.expect("its server says what a name in it is");
    assert!(hover.markdown.contains("class Object"));

    // Reading everything again, as after a checkout, leaves it alone.
    projects.update(cx, |projects, cx| {
        let root = Path::new(fixtures::TARKKA_ROOT);
        projects.refresh_documents(root, |_| true, cx).detach();
    });
    cx.run_until_parked();
    assert_eq!(text_of(&supplied, cx), before);
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| assert!(notices.held().is_empty()));

    drop((supplied, document));
    cx.run_until_parked();
    assert!(!is_open(&projects, &key, cx));
}

#[gpui::test]
async fn a_file_a_server_supplies_is_only_ever_in_that_server(cx: &mut TestAppContext) {
    let projects = cx.new(|_| fixtures::trusting(Arc::default()));
    projects.update(cx, |projects, cx| {
        projects.set_language_servers(Arc::new(FakeLanguageServers), cx)
    });
    let (java, key, supplied) = open_supplied(&projects, cx).await;
    let [first, second] = FAKE_JAVA_SERVERS;
    assert_eq!(server_of(&supplied, cx).as_deref(), Some(first));
    let choose = |server: Option<&str>, cx: &mut TestAppContext| {
        let choices = ServerChoices {
            servers: [("java".to_owned(), server.map(str::to_owned))].into(),
            ..ServerChoices::default()
        };
        projects.update(cx, |projects, cx| {
            projects.set_server_choices([(TARKKA, choices)], cx)
        });
    };
    // Another server doesn't know it, so it's only text until its own runs again.
    choose(Some(second), cx);
    assert_eq!(server_of(&java, cx).as_deref(), Some(second));
    assert_eq!(server_of(&supplied, cx), None);
    choose(Some(first), cx);
    assert_eq!(server_of(&supplied, cx).as_deref(), Some(first));

    let before = text_of(&supplied, cx);
    choose(None, cx);
    assert_eq!(server_of(&supplied, cx), None);
    // Reading everything again doesn't ask for it, which nothing would answer.
    projects.update(cx, |projects, cx| {
        let root = Path::new(fixtures::TARKKA_ROOT);
        projects.refresh_documents(root, |_| true, cx).detach();
    });
    cx.run_until_parked();
    assert_eq!(text_of(&supplied, cx), before);
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| assert!(notices.held().is_empty()));
    drop(supplied);
    cx.run_until_parked();
    // Nothing has its text now.
    let failed = open(&projects, &key, cx).await;
    assert!(matches!(failed, Load::Failed(_)));
    let notices = cx.update(Notices::global);
    notices.read_with(cx, |notices, _| {
        let [notice] = notices.held()[..] else {
            panic!("it's reported once");
        };
        assert_eq!(notice.notice.title, "Couldn't open Object.java");
    });
}
