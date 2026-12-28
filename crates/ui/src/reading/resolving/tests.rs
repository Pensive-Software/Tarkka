use gpui::{Modifiers, Point, TestAppContext};
use model::{ForgeProblem, PullRequest, WriteProblem};

use crate::reading::{
    comments::{Comment, CommentId},
    lines::RowKind,
    saving::{Saving, tests::Shown},
    tests::settle,
};

#[derive(Debug, PartialEq)]
struct ThreadOnPage {
    resolved: bool,
    open: bool,
    in_the_code: bool,
}

const RESOLVED: ThreadOnPage = ThreadOnPage {
    resolved: true,
    open: false,
    in_the_code: true,
};
const REOPENED: ThreadOnPage = ThreadOnPage {
    resolved: false,
    open: true,
    in_the_code: true,
};

impl Shown<'_> {
    /// Opens the first thread that's on lines of code. Threads on a whole file start out open.
    fn open_thread(&mut self) -> CommentId {
        let id = self.view().update_in(self.cx, |view, window, cx| {
            let on_lines = |comment: &&Comment| !comment.is_on_file();
            let id = view.comments.unresolved().find(on_lines).unwrap().id;
            view.go_to_comment(id, window, cx);
            view.toggle_thread(id, cx);
            id
        });
        settle(self.cx);
        id
    }

    fn point_at(&mut self, id: CommentId) {
        let view = self.view();
        let card = view.update_in(self.cx, |view, window, _| view.on_card(id, window));
        self.cx
            .simulate_mouse_move(card.unwrap(), None, Modifiers::none());
        settle(self.cx);
    }

    fn point_away(&mut self) {
        self.cx
            .simulate_mouse_move(Point::default(), None, Modifiers::none());
        settle(self.cx);
    }

    fn shows(&mut self, id: CommentId) -> ThreadOnPage {
        self.view().read_with(self.cx, |view, _| {
            let comment = view.comments.get(id).unwrap();
            ThreadOnPage {
                resolved: comment.thread.resolved,
                open: comment.state.is_open(),
                in_the_code: (view.lines.rows.iter()).any(|row| row.kind == RowKind::Comment(id)),
            }
        })
    }

    fn not_resolved(&mut self, id: CommentId) -> Option<String> {
        self.view().read_with(self.cx, |view, _| {
            match &view.comments.get(id).unwrap().saving {
                Saving::Failed(failed) => Some(failed.why.to_string()),
                _ => None,
            }
        })
    }

    fn is_resolved_there(&mut self, id: CommentId) -> bool {
        let thread = self.view().read_with(self.cx, |view, _| {
            let comment = view.comments.get(id).unwrap();
            comment.thread.on_forge.clone().unwrap().id
        });
        let threads = self.read_there().threads.into_iter();
        let mut on_forge = threads.filter(|it| it.on_forge.as_ref().unwrap().id == thread);
        on_forge.next().unwrap().resolved
    }
}

#[gpui::test]
fn a_resolved_thread_closes_at_once_and_can_be_reopened_in_place(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    assert!(page.cx.debug_bounds("button:Resolve").is_none());
    page.point_at(id);
    let slow = page.hold();
    page.click("button:Resolve");
    assert_eq!(page.shows(id), RESOLVED);
    assert!(!page.is_resolved_there(id));
    drop(slow);
    settle(page.cx);
    assert!(page.is_resolved_there(id));
    page.click("button:Reopen");
    assert_eq!(page.shows(id), REOPENED);
    assert!(!page.is_resolved_there(id));

    page.click("button:Resolve");
    page.close();
    page.open();
    let away = page.view().read_with(page.cx, |view, _| {
        let away = view.comments.folded_away().last().unwrap().id;
        assert!(view.comments.unresolved().all(|comment| comment.id != id));
        away
    });
    assert!(!page.shows(away).in_the_code);
}

#[gpui::test]
fn a_thread_that_couldnt_be_resolved_says_why_and_stays_open(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    page.forge.fail(Some(ForgeProblem::Offline));
    page.point_at(id);
    page.click("button:Resolve");
    assert_eq!(page.shows(id), REOPENED);
    let why = "Can't reach GitHub, so this isn't resolved";
    assert_eq!(page.not_resolved(id).as_deref(), Some(why));
    page.forge.fail(None);
    page.point_away();
    page.click("button:Resolve");
    assert_eq!(page.not_resolved(id), None);
    assert!(page.is_resolved_there(id));

    page.forge.fail_writes(Some(WriteProblem::Unanswered));
    page.click("button:Reopen");
    let why = "GitHub didn't answer, so this may not be reopened";
    assert_eq!(page.not_resolved(id).as_deref(), Some(why));
    // GitHub did reopen the thread, so reading the pull request again clears the message.
    page.on_forge
        .update(page.cx, |forge, cx| forge.read(cx))
        .detach();
    settle(page.cx);
    assert_eq!(page.not_resolved(id), None);
    assert_eq!(page.shows(id), REOPENED);
}

#[gpui::test]
fn the_last_click_counts_whatever_the_forge_answers_meanwhile(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    let slow = page.hold();
    page.on_forge
        .update(page.cx, |forge, cx| forge.read(cx))
        .detach();
    page.point_at(id);
    page.click("button:Resolve");
    drop(slow);
    settle(page.cx);
    assert_eq!(page.shows(id), RESOLVED);

    page.click("button:Reopen");
    page.view()
        .update(page.cx, |view, cx| view.turn_resolved(id, cx));
    // Run until the forge has resolved the thread, but stop before its answer reaches the page.
    while !page.is_resolved_there(id) {
        assert!(page.cx.executor().tick());
    }
    page.view()
        .update(page.cx, |view, cx| view.turn_resolved(id, cx));
    settle(page.cx);
    assert_eq!(page.shows(id), REOPENED);
    assert!(!page.is_resolved_there(id));
}

#[gpui::test]
fn a_thread_resolved_in_the_list_stays_there_until_the_page_closes(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.click("button:Comments 9");
    page.press("space");
    let listed = |page: &mut Shown| {
        page.view().read_with(page.cx, |view, _| {
            let chosen = view.comment_list.chosen().unwrap();
            let items = view.comments.threads().map(|comment| comment.id);
            (chosen, items.collect::<Vec<_>>(), view.waiting())
        })
    };
    let (id, before, waiting) = listed(&mut page);
    page.click("button:Resolve");
    assert_eq!(listed(&mut page), (id, before, waiting - 1));
    assert!(page.is_resolved_there(id));
    page.press("e");
    assert!(!page.is_resolved_there(id));
    // With the list closed, no thread is selected and the key does nothing.
    page.press("escape e");
    assert!(!page.is_resolved_there(id));
}

#[gpui::test]
fn someone_who_may_not_resolve_a_thread_isnt_offered_to(cx: &mut TestAppContext) {
    let not_allowed = |full: &mut PullRequest| {
        let threads = full.threads.iter_mut();
        for on_forge in threads.filter_map(|thread| thread.on_forge.as_mut()) {
            on_forge.can_resolve = false;
        }
    };
    let mut page = Shown::with(not_allowed, cx);
    let id = page.open_thread();
    page.point_at(id);
    assert!(page.cx.debug_bounds("button:Resolve").is_none());
}
