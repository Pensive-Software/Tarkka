use gpui::{AppContext, Entity, TestAppContext};
use model::fixtures::{
    TARKKA, just_read,
    pull_requests::{branch_files, busy},
};

use super::*;
use crate::pull_requests::filter::By;

fn finder(cx: &mut TestAppContext) -> Entity<Finder> {
    let list = cx.update(|cx| just_read(busy(), cx));
    cx.new(|cx| Finder::new(list, None, cx))
}

fn names(finder: &Finder, kind: Kind) -> Vec<SharedString> {
    finder
        .entries(kind)
        .map(|entry| entry.name.clone())
        .collect()
}

#[gpui::test]
fn saving_all_open_makes_a_filter_and_leaves_it_whole(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        finder.change(|filter| filter.set(Value::Folder("berths".into())), cx);
        finder.save(cx);
        assert_eq!(names(finder, Kind::Own), ["berths"]);
        assert_eq!(finder.entry().unwrap().name, "berths");
        finder.show(Place::All, cx);
        assert!(finder.filter().unwrap().is_empty());
    });
}

#[gpui::test]
fn saving_a_changed_suggestion_makes_a_filter_and_leaves_it_as_it_was(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        let suggested = Place::Filter(finder.entries(Kind::Suggested).next().unwrap().id);
        finder.show(suggested, cx);
        let before = finder.filter().unwrap().clone();
        finder.change(|filter| filter.set(Value::Folder("berths".into())), cx);
        let changed = finder.filter().unwrap().clone();
        finder.save(cx);
        let entry = finder.entry().unwrap();
        assert_eq!((entry.kind, entry.saved()), (Kind::Own, &changed));
        finder.show(suggested, cx);
        let entry = finder.entry().unwrap();
        assert_eq!((entry.kind, entry.saved()), (Kind::Suggested, &before));
        assert!(!entry.changed());
    });
}

#[gpui::test]
fn a_filter_keeps_its_changes_until_they_are_undone(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        finder.change(|filter| filter.set(Value::State(State::Draft)), cx);
        finder.save(cx);
        let place = finder.place();
        finder.change(|filter| filter.clear(By::State), cx);
        finder.show(Place::All, cx);
        finder.show(place, cx);
        assert!(finder.entry().unwrap().changed());
        finder.undo(cx);
        assert!(!finder.entry().unwrap().changed());
    });
}

#[gpui::test]
fn leaving_a_filter_being_made_drops_it(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        finder.start_new(cx);
        assert_eq!(finder.entry().unwrap().kind, Kind::New);
        finder.show(Place::ForYou, cx);
        assert_eq!(finder.entries(Kind::New).count(), 0);
    });
}

#[gpui::test]
fn a_picked_icon_stays_while_the_filter_changes(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        finder.start_new(cx);
        finder.change(|filter| filter.set(Value::Author("leif".into())), cx);
        assert_eq!(finder.entry().unwrap().look().icon, IconName::User);
        finder.set_icon(IconName::Rocket, cx);
        finder.change(|filter| filter.clear(By::Author), cx);
        assert_eq!(finder.entry().unwrap().look().icon, IconName::Rocket);
    });
}

#[gpui::test]
fn starting_a_filter_again_keeps_the_one_being_made(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        finder.start_new(cx);
        finder.change(|filter| filter.set(Value::Author("leif".into())), cx);
        finder.start_new(cx);
        assert!(!finder.filter().unwrap().is_empty());
    });
}

#[gpui::test]
fn a_filter_whose_name_is_cleared_goes_by_what_it_filters_by(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        finder.change(|filter| filter.set(Value::Folder("berths".into())), cx);
        finder.save(cx);
        finder.rename("Mine".into(), cx);
        let place = finder.place();
        assert_eq!(finder.title(place).0, "Mine");
        finder.rename(" ".into(), cx);
        assert_eq!(finder.title(place).0, "berths");
    });
}

#[gpui::test]
fn a_space_after_the_search_changes_nothing(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        finder.change(|filter| filter.text = "ramp".into(), cx);
        finder.save(cx);
        finder.change(|filter| filter.text = "ramp ".into(), cx);
        assert!(!finder.entry().unwrap().changed());
    });
}

#[gpui::test]
fn two_worktrees_on_one_list_each_go_by_their_own_branch(cx: &mut TestAppContext) {
    let list = cx.update(|cx| just_read(busy(), cx));
    let [one, other] = [(); 2].map(|()| cx.new(|cx| Finder::new(list.clone(), None, cx)));
    one.update(cx, |finder, cx| finder.set_branch_files(branch_files(), cx));
    list.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let nearby = |finder: &Entity<Finder>| finder.read_with(cx, |it, cx| it.nearby(cx).count());
    assert_eq!([nearby(&one), nearby(&other)], [2, 0]);
}

/// One in a window on the sample project, which saves its filters.
fn saving(cx: &mut TestAppContext) -> Entity<Finder> {
    let list = cx.update(|cx| {
        crate::pull_requests::declare_settings(cx);
        just_read(busy(), cx)
    });
    cx.new(|cx| Finder::new(list, Some(TARKKA), cx))
}

fn save_berths(finder: &Entity<Finder>, cx: &mut TestAppContext) {
    finder.update(cx, |finder, cx| {
        finder.show(Place::All, cx);
        finder.change(|filter| filter.set(Value::Folder("berths".into())), cx);
        finder.save(cx);
    });
    cx.run_until_parked();
}

fn own(finder: &Entity<Finder>, cx: &mut TestAppContext) -> Vec<SharedString> {
    finder.read_with(cx, |finder, _| names(finder, Kind::Own))
}

#[gpui::test]
fn another_window_follows_what_one_saves(cx: &mut TestAppContext) {
    let one = saving(cx);
    save_berths(&one, cx);
    let other = saving(cx);
    assert_eq!(own(&other, cx), ["berths"]);
    let place = other.update(cx, |finder, cx| {
        let place = Place::Filter(finder.entries(Kind::Own).next().unwrap().id);
        finder.show(place, cx);
        finder.change(|filter| filter.set(Value::Author("leif".into())), cx);
        place
    });

    one.update(cx, |finder, cx| {
        finder.rename("Mine".into(), cx);
        finder.set_icon(IconName::Rocket, cx);
    });
    cx.run_until_parked();
    other.read_with(cx, |finder, _| {
        let (name, look) = finder.title(place);
        assert_eq!((name.as_ref(), look.icon), ("Mine", IconName::Rocket));
        assert!(finder.entry().unwrap().changed(), "its changes are lost");
    });

    one.update(cx, |finder, cx| finder.remove(cx));
    cx.run_until_parked();
    assert!(own(&other, cx).is_empty());
    assert_eq!(other.read_with(cx, |finder, _| finder.place()), Place::All);
}

#[gpui::test]
fn a_name_is_saved_when_typing_stops_or_its_window_closes(cx: &mut TestAppContext) {
    let one = saving(cx);
    save_berths(&one, cx);
    one.update(cx, |finder, cx| finder.rename("Mi".into(), cx));
    cx.executor().advance_clock(NAME_SETTLES);
    cx.run_until_parked();
    let other = saving(cx);
    assert_eq!(own(&other, cx), ["Mi"]);

    one.update(cx, |finder, cx| finder.rename("Mine".into(), cx));
    cx.update(|_| drop(one));
    cx.run_until_parked();
    assert_eq!(own(&other, cx), ["Mine"]);
}

#[gpui::test]
fn suggestions_an_older_version_hid_come_back(cx: &mut TestAppContext) {
    let one = saving(cx);
    let source = "[pull_requests]\nhidden_suggestions = [\"Quick reviews\", \"New since review\"]\n\n[[pull_requests.filters]]\nname = \"Quick reviews\"\nmax_lines = 50\n";
    let problems = cx.update(|cx| Settings::load_project(TARKKA, source, cx));
    assert!(problems.is_empty(), "{problems:?}");
    cx.run_until_parked();
    assert_eq!(own(&one, cx), ["Quick reviews"]);
    let suggested = one.read_with(cx, |finder, _| finder.entries(Kind::Suggested).count());
    assert_eq!(suggested, 3);
}

#[gpui::test]
fn a_filter_that_cant_be_saved_says_so_and_stays(cx: &mut TestAppContext) {
    let one = saving(cx);
    cx.update(|cx| Settings::load_project(TARKKA, "theme = ", cx));
    save_berths(&one, cx);
    cx.update(|cx| Settings::load("", cx));
    cx.run_until_parked();
    assert_eq!(own(&one, cx), ["berths"]);
    let notices = cx.update(|cx| Notices::global(cx).read(cx).errors_reported());
    assert_eq!(notices, 1);
}
