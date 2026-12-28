use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use gpui::TestAppContext;
use model::{
    DiffLine, ReviewPlace,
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
    /// Pushes a line above the ones in its first file, and nothing looks for it yet.
    fn push(&mut self) {
        self.pull = reading::push_everyday(&self.git, &self.forge, &self.repository, &self.pull);
    }

    fn pushed(&mut self) {
        self.push();
        self.come_back();
    }

    /// Comes back to the page after a commit that leaves `path` as it was before the pull request.
    fn take_back(&mut self, path: &Path) {
        let (git, forge) = (&self.git, &self.forge);
        self.pull = reading::push(git, forge, &self.repository, &self.pull, |base, head| {
            match base.get(path) {
                Some(before) => head.insert(path.into(), before.clone()),
                None => head.remove(path),
            };
        });
        self.come_back();
    }

    /// Long enough after the last time for each commit there is.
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

    fn tells(&mut self) -> bool {
        self.cx.debug_bounds("new-commits").is_some()
    }

    /// The line that the only comment that isn't sent is on.
    fn line(&mut self) -> usize {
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
    let line = page.line();
    assert!(!page.tells());
    page.pushed();
    assert!(page.tells());
    assert_eq!(page.line(), line);

    // Those that are on the page stay when the new ones can't be read.
    page.git.refuse_writes(Some(RefusedWrite::PullRequest));
    page.click("button:Show it");
    assert!(page.tells());
    assert_eq!(page.line(), line);
    page.git.refuse_writes(None);
    page.click("button:Show it");
    assert!(!page.tells());
    assert_eq!(page.line(), line + 1);
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.there(), [("Which berth?".into(), on_line(line + 1))]);
}

#[gpui::test]
fn a_comment_added_while_they_re_read_goes_on_its_line_in_them(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space down c");
    page.cx.simulate_input("Which berth?");
    page.pushed();
    page.view().update_in(page.cx, |view, window, cx| {
        view.show_commits(cx);
        view.add_comment(&AddComment, window, cx);
    });
    let line = page.line();
    settle(page.cx);
    assert_eq!(page.line(), line + 1);
    assert_eq!(page.here(), [saved("Which berth?")]);
    assert_eq!(page.there(), [("Which berth?".into(), on_line(line + 1))]);
}

#[gpui::test]
fn what_s_being_written_moves_or_stays_here_when_its_file_goes(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space down c");
    page.cx.simulate_input("Which berth?");
    page.pushed();
    page.click("button:Show it");
    assert!(page.here().is_empty());
    assert!(page.there().is_empty());

    let path = page.view().read_with(page.cx, |view, _| {
        let target = view.writing.as_ref().unwrap().target();
        view.files[target.file()].file.change.path.clone()
    });
    page.take_back(&path);
    page.click("button:Show it");
    let why = "The code it's on changed, so GitHub can't take it";
    assert_eq!(page.here(), [("Which berth?".into(), Some(why.into()))]);
    assert!(page.there().is_empty());
    assert_eq!(page.asked_about(), 1);
}

#[gpui::test]
fn changes_to_a_comment_stay_here_when_its_file_goes(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.press("space down c");
    page.finish("Which berth?");
    page.click("button:Edit");
    page.press(&secondary("a"));
    page.cx.simulate_input("Which pi");
    let path = page.read_there().threads.last().unwrap().path.clone();
    page.take_back(&path);
    page.click("button:Show it");
    assert_eq!(page.texts_there(), ["Which berth?"]);
    let here = page.here().into_iter().map(|(text, _)| text);
    assert_eq!(here.collect::<Vec<_>>(), ["Which berth?", "Which pi"]);
}

#[gpui::test]
fn a_comment_refused_for_them_is_saved_once_they_re_shown(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    page.push();
    page.press("space down c");
    page.finish("Which berth?");
    let line = page.line();
    assert!(page.here()[0].1.is_some() && page.there().is_empty());
    assert!(page.tells());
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
    page.take_back(&was.path);
    page.click("button:Show it");
    assert!(!on_page(&mut page).0);
    page.pushed();
    page.click("button:Show it");
    assert_eq!(on_page(&mut page), (true, was));
}

#[gpui::test]
fn coming_back_soon_after_reads_nothing(cx: &mut TestAppContext) {
    let mut page = Shown::new(cx);
    let minute = Duration::from_secs(60);
    page.come_back_at(minute);
    page.push();
    page.come_back_at(minute + Duration::from_secs(59));
    assert!(!page.tells());
    page.come_back_at(2 * minute);
    assert!(page.tells());
}
