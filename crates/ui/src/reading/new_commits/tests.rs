use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use gpui::TestAppContext;
use model::{
    DiffLine, ForgeProblem, ReviewPlace,
    fixtures::{RefusedWrite, reading},
};

use crate::{
    reading::{
        AddComment,
        saving::tests::{Shown, on_line, saved},
        tests::settle,
    },
    test_support::secondary,
};

impl Shown<'_> {
    /// Pushes a commit that adds a line at the top of the first file. The page doesn't know yet.
    fn push(&mut self) {
        self.pull = reading::push_everyday(&self.git, &self.forge, &self.repository, &self.pull);
    }

    fn push_and_come_back(&mut self) {
        self.push();
        self.come_back();
    }

    /// Pushes a commit that undoes everything the pull request changed in `path`, so the file is no
    /// longer part of it. Then comes back to the page.
    fn push_without_changes_to(&mut self, path: &Path) {
        let (git, forge) = (&self.git, &self.forge);
        self.pull = reading::push(git, forge, &self.repository, &self.pull, |base, head| {
            match base.get(path) {
                Some(before) => head.insert(path.into(), before.clone()),
                None => head.remove(path),
            };
        });
        self.come_back();
    }

    /// Comes back to the page at a later time after each push, so that the page reads again.
    fn come_back(&mut self) {
        let minutes = self.read_there().commits.len() as u64;
        self.come_back_at(Duration::from_secs(60 * minutes));
    }

    fn come_back_at(&mut self, at: Duration) {
        self.view().update(self.cx, |view, cx| {
            view.catch_up(SystemTime::UNIX_EPOCH + at, cx);
        });
        settle(self.cx);
    }

    fn says_new_commits(&mut self) -> bool {
        self.cx.debug_bounds("new-commits").is_some()
    }

    /// The line that the only unsent comment is on.
    fn comment_line(&mut self) -> usize {
        match self.places()[..] {
            [
                ReviewPlace::Lines {
                    first: DiffLine::New(line),
                    ..
                },
            ] => line,
            ref places => panic!("it's on {places:?}"),
        }
    }
}

#[gpui::test]
fn new_commits_wait_until_they_re_asked_for(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space down c");
    page.finish("Which berth?");
    let line = page.comment_line();
    assert!(!page.says_new_commits());
    page.push_and_come_back();
    assert!(page.says_new_commits());
    assert_eq!(page.comment_line(), line);

    // When the new files can't be read, the page keeps the old ones.
    page.git.refuse_writes(Some(RefusedWrite::PullRequest));
    page.click("button:Show it");
    assert!(page.says_new_commits());
    assert_eq!(page.comment_line(), line);
    page.git.refuse_writes(None);
    page.click("button:Show it");
    assert!(!page.says_new_commits());
    assert_eq!(page.comment_line(), line + 1);
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.there(), [("Which berth?".into(), on_line(line + 1))]);
}

#[gpui::test]
fn a_comment_added_while_new_commits_are_read_moves_with_its_line(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space down c");
    page.cx.simulate_input("Which berth?");
    page.push_and_come_back();
    page.view().update_in(page.cx, |view, window, cx| {
        view.show_commits(cx);
        view.add_comment(&AddComment, window, cx);
    });
    let line = page.comment_line();
    settle(page.cx);
    assert_eq!(page.comment_line(), line + 1);
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.there(), [("Which berth?".into(), on_line(line + 1))]);
}

#[gpui::test]
fn an_unfinished_comment_moves_with_its_line_and_is_kept_when_its_file_goes(
    cx: &mut TestAppContext,
) {
    let mut page = Shown::new(cx);
    page.press("space down c");
    page.cx.simulate_input("Which berth?");
    page.push_and_come_back();
    page.click("button:Show it");
    assert!(page.here().is_empty());
    assert!(page.there().is_empty());

    let path = page.view().read_with(page.cx, |view, _| {
        let target = view.writing.as_ref().unwrap().target();
        view.files[target.file()].file.change.path.clone()
    });
    page.push_without_changes_to(&path);
    page.click("button:Show it");
    let why = "The code it's on changed, so GitHub can't take it";
    assert_eq!(page.here(), [("Which berth?".into(), Some(why.into()))]);
    assert!(page.there().is_empty());
    assert_eq!(page.asked_about(), 1);
}

#[gpui::test]
fn an_unfinished_edit_is_kept_when_its_file_goes(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space down c");
    page.finish("Which berth?");
    page.click("button:Edit");
    page.press(&secondary("a"));
    page.cx.simulate_input("Which pi");
    let path = page.read_there().threads.last().unwrap().path.clone();
    page.push_without_changes_to(&path);
    page.click("button:Show it");
    assert_eq!(page.texts_there(), ["Which berth?"]);
    let here = page.here().into_iter().map(|(text, _)| text);
    assert_eq!(here.collect::<Vec<_>>(), ["Which berth?", "Which pi"]);
}

#[gpui::test]
fn a_comment_refused_for_newer_commits_is_saved_once_they_re_shown(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.push();
    page.press("space down c");
    page.finish("Which berth?");
    let line = page.comment_line();
    assert!(page.here()[0].1.is_some() && page.there().is_empty());
    assert!(page.says_new_commits());
    page.click("button:Show them");
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.there(), [("Which berth?".into(), on_line(line + 1))]);
}

#[gpui::test]
fn a_thread_is_on_its_lines_again_once_its_file_is_back(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let id = page.open_thread();
    let on_page = |page: &mut Shown| {
        let view = page.view();
        view.read_with(page.cx, |view, _| {
            let comment = view.comments.get(id).unwrap();
            (comment.file.is_some(), comment.thread.clone())
        })
    };
    let (_, was) = on_page(&mut page);
    page.push_without_changes_to(&was.path);
    page.click("button:Show it");
    assert!(!on_page(&mut page).0);
    page.push_and_come_back();
    page.click("button:Show it");
    assert_eq!(on_page(&mut page), (true, was));
}

#[gpui::test]
fn coming_back_within_a_minute_doesn_t_read_again(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let minute = Duration::from_secs(60);
    page.come_back_at(minute);
    page.push();
    page.come_back_at(minute + Duration::from_secs(59));
    assert!(!page.says_new_commits());
    page.come_back_at(2 * minute);
    assert!(page.says_new_commits());
}

#[gpui::test]
fn commits_that_were_shown_aren_t_new_when_it_opens_from_an_older_list(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let listed = page.pull.clone();
    page.push_and_come_back();
    page.click("button:Show it");
    page.close();
    page.pull = listed;
    page.forge.fail(Some(ForgeProblem::Offline));
    page.open();
    assert!(!page.says_new_commits());
}
