use gpui::{AppContext, Entity, TestAppContext};
use model::fixtures::pull_requests::{busy, small};

use super::*;
use crate::pull_requests::filter::By;

fn finder(cx: &mut TestAppContext) -> Entity<Finder> {
    cx.new(|_| Finder::new(Some(busy())))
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
fn keeping_a_suggestion_makes_it_yours(cx: &mut TestAppContext) {
    finder(cx).update(cx, |finder, cx| {
        let quick = finder.entries(Kind::Suggested).next().unwrap().id;
        finder.show(Place::Filter(quick), cx);
        finder.save(cx);
        assert_eq!(names(finder, Kind::Own), ["Quick reviews"]);
        assert!(!names(finder, Kind::Suggested).contains(&"Quick reviews".into()));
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
fn a_short_list_gets_no_suggestions(cx: &mut TestAppContext) {
    let finder = cx.new(|_| Finder::new(Some(small())));
    finder.read_with(cx, |finder, _| {
        assert_eq!(finder.entries(Kind::Suggested).count(), 0)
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
