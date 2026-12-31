use std::{path::Path, sync::Arc};

use gpui::{AppContext as _, Entity, TestAppContext};

use super::*;
use crate::{
    Blame, DiffLine, Earlier, FileKey, GitBackend as _, Load, Source, Trust,
    fixtures::{self, FailingRead, FakeGit},
};

const ROOT: &str = fixtures::TARKKA_ROOT;
/// Changed by the newest commit, and not since.
const LIB: &str = "crates/ui/src/lib.rs";

struct OpenFile {
    projects: Entity<Projects>,
    document: Entity<Document>,
    git: Arc<FakeGit>,
}

async fn open_with_blame(source: Source, cx: &mut TestAppContext) -> OpenFile {
    let opened = open(source, cx).await;
    opened.read_blame(cx);
    cx.run_until_parked();
    opened
}

/// Opens [`LIB`].
async fn open(source: Source, cx: &mut TestAppContext) -> OpenFile {
    open_file(Arc::default(), source, LIB, cx).await
}

async fn open_file(
    git: Arc<FakeGit>,
    source: Source,
    path: &str,
    cx: &mut TestAppContext,
) -> OpenFile {
    let projects = cx.new(|_| Projects::new(git.clone()));
    let key = FileKey {
        source,
        path: path.into(),
    };
    let opening = projects.update(cx, |projects, cx| {
        projects.open_document(ROOT.into(), key, cx)
    });
    let document = opening.await.document().unwrap().clone();
    OpenFile {
        projects,
        document,
        git,
    }
}

impl OpenFile {
    fn read_blame(&self, cx: &mut TestAppContext) {
        self.projects.update(cx, |projects, cx| {
            projects.read_blame(Path::new(ROOT), &self.document, cx)
        });
    }

    /// Commits what's on disk at `path`.
    fn commit(&self, path: &str) {
        let (root, trust) = (Path::new(ROOT), Trust::Trusted);
        let staged = [path.into()];
        self.git.set_staged(root, trust, &staged, true).unwrap();
        self.git.commit(root, trust, "Commit it").unwrap();
    }

    fn refresh(&self, cx: &mut TestAppContext) {
        self.projects.update(cx, |projects, cx| {
            let refresh = projects.refresh_documents(Path::new(ROOT), |_| true, cx);
            refresh.detach();
        });
    }

    fn blame(&self, side: DocumentSide, cx: &TestAppContext) -> Option<Load<Arc<Blame>>> {
        self.document.read_with(cx, |it, _| it.blame(side).cloned())
    }
}

fn newest(git: &FakeGit) -> String {
    let changes = git.changes(Path::new(ROOT), Trust::Trusted, Earlier::up_to(0), None);
    changes.unwrap().commits[0].sha.to_string()
}

fn has_lines_from(blame: &Blame, sha: &str) -> bool {
    (0..blame.line_count()).any(|line| blame.line(line).is_some_and(|it| it.sha == sha))
}

#[gpui::test]
async fn a_file_on_disk_has_blame_only_for_its_committed_lines(cx: &mut TestAppContext) {
    let opened = open_with_blame(Source::Uncommitted, cx).await;
    let base = opened.blame(DocumentSide::Base, cx).unwrap();
    assert!(has_lines_from(base.ready().unwrap(), &newest(&opened.git)));
    assert!(opened.blame(DocumentSide::New, cx).is_none());
}

#[gpui::test]
async fn a_commits_new_side_has_blame_only_for_the_lines_it_added(cx: &mut TestAppContext) {
    let sha = newest(&FakeGit::default());
    let opened = open_with_blame(Source::Commit(sha.clone().into()), cx).await;
    let new = opened.blame(DocumentSide::New, cx).unwrap();
    let new = new.ready().unwrap();
    let lines: Vec<_> = (0..new.line_count()).map(|line| new.line(line)).collect();
    assert!(lines.contains(&None) && has_lines_from(new, &sha));
    assert!(lines.iter().flatten().all(|it| it.sha == sha));
    let base = opened.blame(DocumentSide::Base, cx).unwrap();
    assert!(!has_lines_from(base.ready().unwrap(), &sha));
}

#[gpui::test]
async fn blame_stays_while_it_s_read_again_for_the_same_lines(cx: &mut TestAppContext) {
    let opened = open_with_blame(Source::Uncommitted, cx).await;
    let replaced = newest(&opened.git);
    opened
        .git
        .amend(Path::new(ROOT), Trust::Trusted, "Amended elsewhere")
        .unwrap();
    opened.refresh(cx);
    let mut seen = Vec::new();
    while cx.executor().tick() {
        let blame = opened.blame(DocumentSide::Base, cx);
        let ready = blame.as_ref().and_then(|it| it.ready());
        seen.push(ready.map(|it| has_lines_from(it, &replaced)));
    }
    assert_eq!(seen.first(), Some(&Some(true)));
    assert_eq!(seen.last(), Some(&Some(false)));
    assert!(!seen.contains(&None), "it went away while it was read");
}

#[gpui::test]
async fn committing_the_file_reads_blame_for_its_new_lines(cx: &mut TestAppContext) {
    let opened = open_with_blame(Source::Uncommitted, cx).await;
    let changed = b"// Changed since.\n";
    let path = Path::new(LIB);
    (opened.git)
        .write_file(Path::new(ROOT), path, changed)
        .unwrap();
    opened.commit(LIB);
    opened.refresh(cx);
    cx.run_until_parked();
    let base = opened.blame(DocumentSide::Base, cx).unwrap();
    assert!(has_lines_from(base.ready().unwrap(), &newest(&opened.git)));
}

#[gpui::test]
async fn a_new_file_has_blame_once_it_s_committed(cx: &mut TestAppContext) {
    let added = "crates/ui/src/added.rs";
    let git = Arc::new(FakeGit::default());
    let root = Path::new(ROOT);
    git.create_file(root, Path::new(added)).unwrap();
    git.write_file(root, Path::new(added), b"// Added.\n")
        .unwrap();
    let opened = open_file(git, Source::Uncommitted, added, cx).await;
    opened.read_blame(cx);
    cx.run_until_parked();
    assert!(opened.blame(DocumentSide::Base, cx).is_none());
    opened.commit(added);
    opened.refresh(cx);
    cx.run_until_parked();
    let base = opened.blame(DocumentSide::Base, cx).unwrap();
    assert!(has_lines_from(base.ready().unwrap(), &newest(&opened.git)));
}

#[gpui::test]
async fn blame_that_couldnt_be_read_is_read_only_when_asked_again(cx: &mut TestAppContext) {
    let opened = open(Source::Uncommitted, cx).await;
    opened.git.fail(Some(FailingRead::Blame));
    opened.read_blame(cx);
    cx.run_until_parked();
    opened.git.fail(None);
    opened.refresh(cx);
    cx.run_until_parked();
    let failed = opened.blame(DocumentSide::Base, cx);
    assert!(matches!(failed, Some(Load::Failed(_))));
    opened.read_blame(cx);
    cx.run_until_parked();
    let read = opened.blame(DocumentSide::Base, cx).unwrap();
    assert!(read.ready().is_some());
}

#[gpui::test]
async fn blame_isnt_read_again_for_the_same_commit(cx: &mut TestAppContext) {
    let opened = open_with_blame(Source::Uncommitted, cx).await;
    opened.git.fail(Some(FailingRead::Blame));
    opened.refresh(cx);
    cx.run_until_parked();
    let blame = opened.blame(DocumentSide::Base, cx).unwrap();
    assert!(blame.ready().is_some());
}

/// As for a file in Git LFS, whose few lines in Git aren't the ones that are checked out.
#[gpui::test]
async fn blame_that_counts_other_lines_isnt_shown(cx: &mut TestAppContext) {
    let opened = open(Source::Uncommitted, cx).await;
    opened.document.update(cx, |document, cx| {
        let file = document.ask_blame(DocumentSide::Base).unwrap();
        let pointer = Blame::new(Vec::new(), vec![None]);
        document.answer_blame(DocumentSide::Base, &file, Ok(pointer), cx);
    });
    let blame = opened.blame(DocumentSide::Base, cx);
    assert!(matches!(blame, Some(Load::Failed(_))));
}

#[gpui::test]
async fn typing_leaves_the_other_lines_their_commits(cx: &mut TestAppContext) {
    let opened = open_with_blame(Source::Uncommitted, cx).await;
    let commits = |cx: &TestAppContext| {
        opened.document.read_with(cx, |document, _| {
            let commit = |line| document.line_commit(DiffLine::New(line)).cloned();
            (0..document.line_count()).map(commit).collect::<Vec<_>>()
        })
    };
    let before = commits(cx);
    assert!(before[0].is_some());
    (opened.document).update(cx, |document, cx| document.edit(0..0, "// Typed.\n", cx));
    cx.run_until_parked();
    let after = commits(cx);
    assert_eq!(after[0], None);
    assert_eq!(after[1..], before);
}
