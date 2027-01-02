use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::{TestAppContext, VisualTestContext};
use model::{
    Commit, GitBackend as _, PullRequestList, Trust,
    fixtures::{self, FailingRead, FakeGit, TARKKA_ROOT, pull_requests},
};

use super::*;
use crate::{
    pull_requests::Finder,
    reading::{ReadingEvent, ReadingView},
    test_support::{ProjectWindow, allow_whole_window},
    text_editing::TextEditing as _,
};

async fn project_window(cx: &mut TestAppContext) -> ProjectWindow<'_> {
    crate::test_support::project_window_on(FakeGit::default(), TARKKA_ROOT, cx).await
}

/// Stays inline: the sample language server only answers with a definition in the file it's
/// asked about, so no click reaches one in another file.
#[gpui::test]
async fn a_definition_in_another_file_opens_it_with_the_cursor_there(cx: &mut TestAppContext) {
    allow_whole_window();
    let (view, _, git, cx) = project_window(cx).await;
    let key = FileKey {
        source: Source::Uncommitted,
        path: fixtures::LANGUAGE_SAMPLE.into(),
    };
    let main_view = view.read_with(cx, |view, _| view.main_view.clone());
    let editor = main_view.read_with(cx, |main_view, _| main_view.editor().clone());
    let model::Version::Text(text) = git.read_file(Path::new(TARKKA_ROOT), &key.path).unwrap()
    else {
        panic!("the sample is text");
    };
    let offset = text.find("fn shorten").unwrap() + "fn ".len();
    editor.update_in(cx, |editor, window, cx| {
        editor.show_definition(key.clone(), offset, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(
        main_view.read_with(cx, |main_view, _| main_view.selected().cloned()),
        Some(key.clone())
    );
    editor.read_with(cx, |editor, cx| {
        assert_eq!(editor.document().unwrap().read(cx).key(), &key);
        assert_eq!(editor.selection().cursor(), offset);
    });
}

fn uncommitted(view: &Entity<ProjectView>, index: usize, cx: &mut VisualTestContext) -> FileKey {
    view.read_with(cx, |view, cx| FileKey {
        source: Source::Uncommitted,
        path: view.worktree.changes(cx).uncommitted[index].path.clone(),
    })
}

fn select(view: &Entity<ProjectView>, key: &FileKey, cx: &mut VisualTestContext) {
    let main_view = view.read_with(cx, |view, _| view.main_view.clone());
    main_view.update(cx, |main_view, cx| main_view.select(key.clone(), cx));
    cx.run_until_parked();
}

/// Stays inline: the cursor is drawn only in a focused editor, and every way a flow has back
/// into the file moves the cursor or leaves the focus outside the editor.
#[gpui::test]
async fn a_tab_shows_its_file_where_the_editor_left_it(cx: &mut TestAppContext) {
    allow_whole_window();
    let (view, _, _, cx) = project_window(cx).await;
    let (first, second) = (uncommitted(&view, 0, cx), uncommitted(&view, 1, cx));
    let main_view = view.read_with(cx, |view, _| view.main_view.clone());
    let editor = main_view.read_with(cx, |main_view, _| main_view.editor().clone());
    let place = |cx: &mut VisualTestContext| editor.read_with(cx, |editor, _| editor.place());
    select(&view, &first, cx);
    editor.update_in(cx, |editor, window, cx| {
        window.focus(&editor.focus_handle(cx), cx)
    });
    cx.simulate_keystrokes("down down");
    let left = place(cx);
    select(&view, &second, cx);
    assert_ne!(place(cx), left);
    select(&view, &first, cx);
    assert_eq!(place(cx), left);
}

/// The page of a commit that another program has amended, so the changes no longer list it.
struct AmendedPage<'a> {
    view: Entity<ProjectView>,
    page: Entity<ReadingView>,
    /// As it was.
    commit: Commit,
    git: Arc<FakeGit>,
    cx: &'a mut VisualTestContext,
}

#[derive(PartialEq)]
enum PageOpened {
    BeforeAmend,
    AfterAmend,
}

/// Git can't read the commit's files while `failing`, from the amend on.
async fn amended_page(
    opened: PageOpened,
    failing: Option<FailingRead>,
    cx: &mut TestAppContext,
) -> AmendedPage<'_> {
    allow_whole_window();
    let (view, projects, git, cx) = project_window(cx).await;
    let root = Path::new(TARKKA_ROOT);
    let commit = view.read_with(cx, |view, cx| view.worktree.changes(cx).commits[0].clone());
    let main_view = view.read_with(cx, |view, _| view.main_view.clone());
    let source = Source::Commit(commit.sha.clone());
    let open = |cx: &mut VisualTestContext| {
        let page = main_view.update(cx, |main_view, cx| main_view.open_page(&source, cx));
        cx.run_until_parked();
        page.unwrap()
    };
    let before = (opened == PageOpened::BeforeAmend).then(|| open(cx));
    git.amend(root, Trust::Trusted, "Amended elsewhere")
        .unwrap();
    let read = projects.update(cx, |projects, cx| projects.read_changes(root.into(), cx));
    read.await.unwrap();
    git.fail(failing);
    AmendedPage {
        page: before.unwrap_or_else(|| open(cx)),
        view,
        commit,
        git,
        cx,
    }
}

/// Stays inline: nothing a person can click opens a commit that isn't listed yet.
#[gpui::test]
async fn a_commit_the_changes_dont_list_opens_with_its_files(cx: &mut TestAppContext) {
    let AmendedPage {
        page, commit, cx, ..
    } = amended_page(PageOpened::AfterAmend, None, cx).await;
    let reading = page.read_with(cx, |page, _| page.reading().map(Path::to_path_buf));
    assert_eq!(
        reading.as_ref(),
        Some(&fixtures::commit_files(&commit.sha)[0].path)
    );
}

/// Stays inline: the page has no button for it on a commit's files yet.
#[gpui::test]
async fn a_file_opens_from_a_commits_page_once_the_changes_dont_list_it(cx: &mut TestAppContext) {
    for opened in [PageOpened::BeforeAmend, PageOpened::AfterAmend] {
        let AmendedPage {
            view,
            page,
            commit,
            cx,
            ..
        } = amended_page(opened, None, cx).await;
        let first = &fixtures::commit_files(&commit.sha)[0];
        let key = FileKey {
            source: Source::Commit(commit.sha.clone()),
            path: first.path.clone(),
        };
        page.update(cx, |_, cx| cx.emit(ReadingEvent::Open(key.path.clone())));
        cx.run_until_parked();
        view.read_with(cx, |view, cx| {
            let main_view = view.main_view.read(cx);
            assert_eq!(main_view.selected(), Some(&key));
            let document = main_view.editor().read(cx).document();
            assert_eq!(document.expect("it's read").read(cx).key(), &key);
            let file = view.worktree.file(&key, cx);
            let file = file.expect("the editor's header needs it");
            assert_eq!((file.added, file.removed), (first.added, first.removed));
        });
        // As does one where something on the page is defined, which is there too.
        let key = FileKey {
            path: fixtures::commit_files(&commit.sha)[1].path.clone(),
            ..key
        };
        page.update(cx, |_, cx| {
            cx.emit(ReadingEvent::OpenDefinition(key.clone(), 3))
        });
        cx.run_until_parked();
        view.read_with(cx, |view, cx| {
            let main_view = view.main_view.read(cx);
            assert_eq!(main_view.selected(), Some(&key));
            assert_eq!(main_view.editor().read(cx).selection().cursor(), 3);
        });
    }
}

/// Stays inline, as the first one does.
#[gpui::test]
async fn a_commit_that_couldnt_be_read_can_be_read_again(cx: &mut TestAppContext) {
    let AmendedPage {
        page,
        commit,
        git,
        cx,
        ..
    } = amended_page(PageOpened::AfterAmend, Some(FailingRead::Commit), cx).await;
    assert!(page.read_with(cx, |page, _| page.unread().is_some()));
    git.fail(None);
    page.update(cx, |_, cx| cx.emit(ReadingEvent::ReadAgain));
    cx.run_until_parked();
    page.read_with(cx, |page, _| {
        assert!(page.unread().is_none());
        assert_eq!(
            page.reading(),
            Some(&*fixtures::commit_files(&commit.sha)[0].path)
        );
    });
}

/// A file that only a commit of the tarkka sample's branch changes.
const COMMITTED: &str = "crates/model/src/projects.rs";
/// A file whose change is staged there, which no commit of the branch changes.
const STAGED: &str = "crates/components/src/palette/row.rs";

/// The Pull Requests page on a list where someone else's pull request changes one file of the
/// branch's.
struct OverlappingPull<'a> {
    number: usize,
    finder: Entity<Finder>,
    projects: Entity<Projects>,
    git: Arc<FakeGit>,
    cx: &'a mut VisualTestContext,
}

impl<'a> OverlappingPull<'a> {
    async fn on(file: &str, cx: &'a mut TestAppContext) -> Self {
        allow_whole_window();
        let (view, projects, git, cx) = project_window(cx).await;
        let mut pulls = pull_requests::busy();
        let me = pulls.me.clone();
        let pull = pulls.open.iter_mut().find(|pull| pull.author != me);
        let pull = pull.expect("someone else's");
        pull.paths = [file.into()].into_iter().collect();
        let number = pull.number;
        let finder = view.update(cx, |view, cx| {
            let list = cx.new(|_| PullRequestList::read_whole(pulls, fixtures::as_of()));
            let finder = cx.new(|cx| Finder::new(list, None, cx));
            view.make_pull_requests(finder.clone(), cx);
            finder
        });
        Self {
            number,
            finder,
            projects,
            git,
            cx,
        }
    }

    fn is_nearby(&mut self) -> bool {
        self.cx.run_until_parked();
        let number = self.number;
        (self.finder).read_with(self.cx, |finder, cx| is_nearby(number, finder, cx))
    }

    /// Does `change` outside Tarkka, then has Tarkka read the changes again.
    async fn outside(&mut self, change: impl FnOnce(&FakeGit, &Path) -> anyhow::Result<()>) {
        let root = Path::new(TARKKA_ROOT);
        change(&self.git, root).unwrap();
        let read = (self.projects).update(self.cx, |projects, cx| {
            projects.read_changes(root.into(), cx)
        });
        read.await.unwrap();
    }
}

fn is_nearby(number: usize, finder: &Finder, cx: &App) -> bool {
    finder.nearby(cx).any(|(pull, _)| pull.number == number)
}

fn create_file(git: &FakeGit, root: &Path) -> anyhow::Result<()> {
    git.create_file(root, Path::new("more.md"))
}

fn commit(git: &FakeGit, root: &Path) -> anyhow::Result<()> {
    git.commit(root, Trust::Trusted, "What was staged")
}

/// Stays inline: no sample pull request changes a file the sample branch does. Git refuses every
/// read after the first, so a second one would lose what was found.
#[gpui::test]
async fn what_the_branch_committed_is_read_once_to_find_pull_requests(cx: &mut TestAppContext) {
    let mut pull = OverlappingPull::on(COMMITTED, cx).await;
    assert!(pull.is_nearby());
    pull.git.fail(Some(FailingRead::ChangedPaths));
    pull.outside(create_file).await;
    assert!(pull.is_nearby());
}

/// Stays inline, as the one above does.
#[gpui::test]
async fn what_the_branch_committed_is_read_again_when_it_couldnt_be(cx: &mut TestAppContext) {
    let mut pull = OverlappingPull::on(COMMITTED, cx).await;
    pull.git.fail(Some(FailingRead::ChangedPaths));
    assert!(!pull.is_nearby());
    pull.git.fail(None);
    pull.outside(create_file).await;
    assert!(pull.is_nearby());
}

/// Stays inline, as the first one does.
#[gpui::test]
async fn a_pull_request_stays_nearby_while_its_file_is_committed(cx: &mut TestAppContext) {
    let mut pull = OverlappingPull::on(STAGED, cx).await;
    assert!(pull.is_nearby());
    let left = Rc::new(Cell::new(false));
    let (number, seen) = (pull.number, left.clone());
    pull.cx.update(|_, cx| {
        cx.observe(&pull.finder, move |finder, cx| {
            seen.set(seen.get() || !is_nearby(number, finder.read(cx), cx));
        })
        .detach();
    });
    pull.outside(commit).await;
    assert!(pull.is_nearby());
    assert!(!left.get(), "it left until the new commit was read");
}

/// Stays inline, as the first one does.
#[gpui::test]
async fn pull_requests_arent_found_by_commits_from_before_a_failed_read(cx: &mut TestAppContext) {
    let mut pull = OverlappingPull::on(COMMITTED, cx).await;
    assert!(pull.is_nearby());
    pull.git.fail(Some(FailingRead::ChangedPaths));
    pull.outside(commit).await;
    assert!(!pull.is_nearby());
}

/// Stays inline, as the other one that goes to a definition does.
#[gpui::test]
async fn a_definition_a_pull_request_doesnt_change_opens_from_its_page(cx: &mut TestAppContext) {
    allow_whole_window();
    let (view, projects, git, cx) = project_window(cx).await;
    projects.update(cx, |projects, cx| {
        projects.set_language_servers(Arc::new(fixtures::FakeLanguageServers), cx)
    });
    let page = view.update_in(cx, |view, window, cx| {
        let list = PullRequestList::read_whole(pull_requests::busy(), fixtures::as_of());
        let list = cx.new(|_| list);
        let finder = cx.new(|cx| Finder::new(list, None, cx));
        view.make_pull_requests(finder, cx);
        view.rail
            .update(cx, |rail, cx| rail.show(Panel::PullRequests, cx));
        let (pull, _, forge) = fixtures::reading::unfinished_on_forge(&git, cx);
        let projects = view.worktree.projects.clone();
        let page = cx.new(|cx| {
            let sign_in = cx.new(|_| crate::sign_in::SignIn::unanswered());
            ReadingView::pull_request(pull, forge, TARKKA_ROOT.into(), projects, sign_in, cx)
        });
        view.show_pull_request(page.clone(), window, cx);
        page
    });
    cx.run_until_parked();
    let source = page.read_with(cx, |page, _| page.source().unwrap());
    let key = FileKey {
        source,
        path: fixtures::reading::UNCHANGED.0.into(),
    };
    page.update(cx, |_, cx| {
        cx.emit(ReadingEvent::OpenDefinition(key.clone(), 3))
    });
    cx.run_until_parked();
    let main_view = view.read_with(cx, |view, cx| {
        assert_eq!(view.panel(cx), Panel::Changes);
        view.main_view.clone()
    });
    main_view.read_with(cx, |main_view, cx| {
        assert_eq!(main_view.selected(), Some(&key));
        let editor = main_view.editor().read(cx);
        assert_eq!(editor.document().unwrap().read(cx).key(), &key);
        assert_eq!(editor.selection().cursor(), 3);
    });
}
